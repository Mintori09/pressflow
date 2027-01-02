use std::{
    process::{Child, Command},
    sync::{Arc, mpsc},
    time::Duration,
};

use calloop::{RegistrationToken, timer::Timer};
use config::{ConfigManager, model::ActionNode};
use executor::{ExecutorConfig, PressflowExecutor};
use ipc::dbus::DaemonEvent;
use pressflow_core::{
    DisplayBackend, HudViewModel, InputEvent, KeyboardMode, SessionState, StateEffect, StateEvent,
    StateMachine, build_hud_view_model,
};
use ui::hud_runtime::HudRuntime;
use wayland::{WaylandBackend, WaylandState};

use crate::{
    action::{parse_key_path, resolve_action_path},
    wm_worker::{LastActionSlot, WmDispatcher},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimerCommand {
    ScheduleCheatsheet(Duration),
    CancelCheatsheet,
    ScheduleWatchdog(Duration),
    CancelWatchdog,
}

fn set_keyboard_mode_and_flush(
    backend: &mut WaylandBackend,
    mode: KeyboardMode,
    action: &str,
) -> Result<(), String> {
    let set_result = backend.set_keyboard_mode(mode);
    let flush_result = backend.connection().flush();
    match (set_result, flush_result) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(err), Ok(())) => Err(format!("failed to {action}: {err}")),
        (Ok(()), Err(err)) => Err(format!("failed to flush after {action}: {err}")),
        (Err(set_err), Err(flush_err)) => Err(format!(
            "failed to {action}: {set_err}; flush also failed: {flush_err}"
        )),
    }
}

pub struct DaemonState {
    config_manager: Arc<ConfigManager>,
    state_machine: StateMachine,
    running: bool,
    settings_child: Option<Child>,
    backend: Option<WaylandBackend>,
    hud: Option<HudRuntime>,
    cheatsheet_timer: Option<RegistrationToken>,
    watchdog_timer: Option<RegistrationToken>,
    pending_timers: Vec<TimerCommand>,
    executor: PressflowExecutor,
    wm: WmDispatcher,
    wm_done_tx: Option<calloop::channel::Sender<()>>,
    last_action: LastActionSlot,
}

impl AsMut<WaylandState> for DaemonState {
    fn as_mut(&mut self) -> &mut WaylandState {
        self.backend
            .as_mut()
            .expect("WaylandBackend must be attached before dispatching Wayland events")
            .as_mut()
    }
}

impl DaemonState {
    pub fn new(config_manager: Arc<ConfigManager>) -> Self {
        let exec_config = ExecutorConfig::from(&config_manager.get().behavior);
        Self {
            config_manager,
            state_machine: StateMachine::new(),
            running: true,
            settings_child: None,
            backend: None,
            hud: None,
            cheatsheet_timer: None,
            watchdog_timer: None,
            pending_timers: Vec::new(),
            executor: PressflowExecutor::new(exec_config),
            wm: WmDispatcher::new(),
            wm_done_tx: None,
            last_action: LastActionSlot::new(),
        }
    }

    pub fn with_runtime(
        config_manager: Arc<ConfigManager>,
        mut backend: WaylandBackend,
        hud: HudRuntime,
        wm_done_tx: calloop::channel::Sender<()>,
    ) -> Self {
        hud.apply_placement(&mut backend);
        let mut state = Self::new(config_manager);
        state.backend = Some(backend);
        state.hud = Some(hud);
        state.wm_done_tx = Some(wm_done_tx);
        if let Err(err) = state.executor.prepare_wm() {
            eprintln!("[daemon] warning: failed to initialize WM adapter: {err}");
        }
        state
    }

    pub fn handle_wm_job_done(&mut self) {
        match self.wm.complete_one() {
            None => eprintln!("[daemon] ignoring stray WM job completion"),
            Some(0) => self.restore_hud_keyboard_focus(),
            Some(_) => {}
        }
    }

    fn restore_hud_keyboard_focus(&mut self) {
        if !self.state_machine.is_active() {
            return;
        }
        let Some(backend) = self.backend.as_mut() else {
            return;
        };
        if !backend.is_visible() {
            return;
        }
        let result = if backend.keyboard_mode() == KeyboardMode::Exclusive {
            let release = set_keyboard_mode_and_flush(
                backend,
                KeyboardMode::None,
                "release keyboard mode before re-grab",
            );
            let grab = set_keyboard_mode_and_flush(
                backend,
                KeyboardMode::Exclusive,
                "re-grab keyboard after wm action",
            );
            release.and(grab)
        } else {
            set_keyboard_mode_and_flush(
                backend,
                KeyboardMode::Exclusive,
                "re-grab keyboard after wm action",
            )
        };
        if let Err(err) = result {
            eprintln!("[daemon] {err}");
        }
    }

    pub(crate) fn shutdown_wm_worker(&mut self, timeout: Duration) {
        self.wm.shutdown(timeout);
    }

    pub fn is_active(&self) -> bool {
        self.state_machine.is_active()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn handle_event(&mut self, event: DaemonEvent) {
        match event {
            DaemonEvent::ToggleHud | DaemonEvent::ToggleHudContext => {
                let cfg = self.config_manager.get();
                let effects = self.state_machine.handle(StateEvent::Toggle, &cfg);
                self.apply_effects(effects);
                if self.state_machine.is_active() {
                    eprintln!("[daemon] HUD opened (toggle)");
                } else {
                    eprintln!("[daemon] HUD closed (toggle)");
                }
            }
            DaemonEvent::ShowHud | DaemonEvent::ShowHudContext => {
                let cfg = self.config_manager.get();
                let effects = self.state_machine.handle(StateEvent::Open, &cfg);
                self.apply_effects(effects);
                eprintln!("[daemon] HUD opened");
            }
            DaemonEvent::HideHud => {
                let cfg = self.config_manager.get();
                let effects = self.state_machine.handle(StateEvent::Close, &cfg);
                self.apply_effects(effects);
                eprintln!("[daemon] HUD closed");
            }
            DaemonEvent::ReloadConfig => match self.config_manager.reload() {
                Ok(()) => eprintln!("[daemon] config reloaded"),
                Err(err) => eprintln!("[daemon] config reload failed: {err}"),
            },
            DaemonEvent::OpenPreferences => self.open_preferences_subprocess(),
            DaemonEvent::Quit => {
                eprintln!("[daemon] quitting");
                let cfg = self.config_manager.get();
                let effects = self.state_machine.handle(StateEvent::Close, &cfg);
                self.apply_effects(effects);
                self.running = false;
            }
            DaemonEvent::OpenGroupPath {
                keys,
                toggle,
                reply,
            } => {
                let result = match parse_key_path(&keys) {
                    Ok(path) => {
                        let cfg = self.config_manager.get();
                        if toggle
                            && self.state_machine.is_active()
                            && self.state_machine.current_path() == path.as_slice()
                        {
                            let effects = self.state_machine.handle(StateEvent::Close, &cfg);
                            self.apply_effects(effects);
                            Ok(())
                        } else {
                            let effects = self.state_machine.handle(StateEvent::OpenAt(path), &cfg);
                            if effects.is_empty() {
                                Err(format!("no group found for key path: {keys}"))
                            } else {
                                self.apply_effects(effects);
                                Ok(())
                            }
                        }
                    }
                    Err(err) => Err(err),
                };
                if let Some(r_tx) = reply {
                    let _ = r_tx.send(result);
                }
            }
            DaemonEvent::RunActionPath { keys, reply } => match parse_key_path(&keys) {
                Ok(path) => {
                    let cfg = self.config_manager.get();
                    if let Some(action) = resolve_action_path(&cfg, &path) {
                        if action.options.ask || action.has_input() {
                            if let Some(r_tx) = reply {
                                let _ = r_tx.send(Err(format!(
                                    "action at '{keys}' requires interactive confirmation or input"
                                )));
                            }
                        } else if action.command.trim_start().starts_with("wm:") {
                            self.dispatch_wm_job(action, None, reply);
                        } else {
                            let seq = self.last_action.next_seq();
                            let res = self.run_action(&action, None);
                            if res.is_ok() {
                                self.last_action.record_if_newer(seq, action, None);
                            }
                            if let Some(r_tx) = reply {
                                let _ = r_tx.send(res);
                            }
                        }
                    } else if let Some(r_tx) = reply {
                        let _ = r_tx.send(Err(format!("no action found for key path: {keys}")));
                    }
                }
                Err(err) => {
                    if let Some(r_tx) = reply {
                        let _ = r_tx.send(Err(err));
                    }
                }
            },
            DaemonEvent::RepeatLast { reply } => {
                let last = self.last_action.get();
                if let Some((action, input)) = last {
                    if action.options.ask {
                        if let Some(r_tx) = reply {
                            let _ = r_tx.send(Err(
                                "cannot repeat action that requires interactive confirmation"
                                    .into(),
                            ));
                        }
                    } else if action.command.trim_start().starts_with("wm:") {
                        self.dispatch_wm_job(action, input, reply);
                    } else {
                        let seq = self.last_action.next_seq();
                        let res = self.run_action(&action, input.as_deref());
                        if res.is_ok() {
                            self.last_action.record_if_newer(seq, action, input);
                        }
                        if let Some(r_tx) = reply {
                            let _ = r_tx.send(res);
                        }
                    }
                } else if let Some(r_tx) = reply {
                    let _ = r_tx.send(Err("no previous action".into()));
                }
            }
            DaemonEvent::ConfigChanged
            | DaemonEvent::FaviconsReady
            | DaemonEvent::DynamicResolved { .. }
            | DaemonEvent::HandoffDone { .. } => {
                self.sync_runtime_from_config();
            }
        }
    }

    pub fn handle_state_event(&mut self, event: StateEvent) {
        let cfg = self.config_manager.get();
        let effects = self.state_machine.handle(event, &cfg);
        self.apply_effects(effects);
    }

    pub fn handle_input_event(&mut self, input_event: InputEvent) {
        let in_input_mode = matches!(self.state_machine.state(), SessionState::Input { .. });
        if in_input_mode && let Some(hud) = self.hud.as_ref() {
            hud.forward_input_event(&input_event);
        }
        let is_resize = matches!(input_event, InputEvent::Resized { .. });
        self.handle_state_event(StateEvent::Input(input_event));
        if (in_input_mode && matches!(self.state_machine.state(), SessionState::Input { .. }))
            || (is_resize && self.state_machine.is_active())
        {
            self.render_hud();
        }
    }

    pub fn apply_effects(&mut self, effects: Vec<StateEffect>) {
        for effect in effects {
            match effect {
                StateEffect::RenderHud => self.render_hud(),
                StateEffect::HideHud => self.hide_hud(),
                StateEffect::SetKeyboardMode(mode) => {
                    if let Some(backend) = self.backend.as_mut()
                        && let Err(err) =
                            set_keyboard_mode_and_flush(backend, mode, "set keyboard mode")
                    {
                        eprintln!("[daemon] {err}");
                    }
                }
                StateEffect::ScheduleCheatsheetTimer(dur) => {
                    self.pending_timers
                        .push(TimerCommand::ScheduleCheatsheet(dur));
                }
                StateEffect::CancelCheatsheetTimer => {
                    self.pending_timers.push(TimerCommand::CancelCheatsheet);
                }
                StateEffect::ScheduleWatchdogTimer(dur) => {
                    self.pending_timers
                        .push(TimerCommand::ScheduleWatchdog(dur));
                }
                StateEffect::CancelWatchdogTimer => {
                    self.pending_timers.push(TimerCommand::CancelWatchdog);
                }
                StateEffect::OpenPreferences => self.open_preferences_subprocess(),
                StateEffect::ExecuteAction { action, input } => {
                    if action.command.trim_start().starts_with("wm:") {
                        self.dispatch_wm_job(action, input, None);
                    } else {
                        match self.executor.execute_with_input(&action, input.as_deref()) {
                            Ok(_) => {
                                self.last_action.record(action, input);
                            }
                            Err(err) => eprintln!("[daemon] action execution failed: {err}"),
                        }
                    }
                }
            }
        }
    }

    fn dispatch_wm_job(
        &mut self,
        action: ActionNode,
        input: Option<String>,
        reply: Option<mpsc::SyncSender<Result<(), String>>>,
    ) {
        // Completion tracking follows the runtime completion channel rather than
        // whether a Wayland backend is attached; worker execution is serialized
        // by the dispatcher queue, so fire-and-forget jobs are never dropped early.
        let done_tx = self.wm_done_tx.clone();
        self.wm.dispatch(
            self.executor.clone(),
            action,
            input,
            self.last_action.clone(),
            reply,
            done_tx,
        );
    }

    fn run_action(
        &mut self,
        action: &config::model::ActionNode,
        input: Option<&str>,
    ) -> Result<(), String> {
        self.executor
            .execute_with_input(action, input)
            .map(|_| ())
            .map_err(|err| err.to_string())
    }

    fn sync_runtime_from_config(&mut self) {
        let cfg = self.config_manager.get();
        self.executor
            .update_config(ExecutorConfig::from(&cfg.behavior));
        if let Some(hud) = self.hud.as_mut() {
            hud.sync_theme(&cfg.appearance);
            if let Some(backend) = self.backend.as_mut() {
                hud.apply_placement(backend);
            }
        }
        if self.state_machine.is_active() {
            self.render_hud();
        }
    }

    fn render_hud(&mut self) {
        let cfg = self.config_manager.get();
        let model = build_hud_view_model(self.state_machine.state(), &cfg, None);
        if let (Some(hud), Some(backend)) = (self.hud.as_mut(), self.backend.as_mut())
            && let Err(err) = hud.render_frame(backend, &model)
        {
            eprintln!("[daemon] failed to render HUD: {err}");
        }
    }

    fn hide_hud(&mut self) {
        let hidden = HudViewModel::default();
        if let (Some(hud), Some(backend)) = (self.hud.as_mut(), self.backend.as_mut())
            && let Err(err) = hud.render_frame(backend, &hidden)
        {
            eprintln!("[daemon] failed to hide HUD: {err}");
        }
    }

    pub(crate) fn apply_pending_timers(
        &mut self,
        loop_handle: &calloop::LoopHandle<'_, DaemonState>,
    ) {
        let commands = std::mem::take(&mut self.pending_timers);
        for cmd in commands {
            match cmd {
                TimerCommand::CancelCheatsheet => {
                    if let Some(token) = self.cheatsheet_timer.take() {
                        loop_handle.remove(token);
                    }
                }
                TimerCommand::ScheduleCheatsheet(dur) => {
                    if let Some(token) = self.cheatsheet_timer.take() {
                        loop_handle.remove(token);
                    }
                    let timer = Timer::from_duration(dur);
                    match loop_handle.insert_source(timer, |_, _, state| {
                        state.cheatsheet_timer = None;
                        state.handle_state_event(StateEvent::CheatsheetTimeout);
                        calloop::timer::TimeoutAction::Drop
                    }) {
                        Ok(token) => self.cheatsheet_timer = Some(token),
                        Err(err) => {
                            eprintln!("[daemon] failed to schedule cheatsheet timer: {err}");
                        }
                    }
                }
                TimerCommand::CancelWatchdog => {
                    if let Some(token) = self.watchdog_timer.take() {
                        loop_handle.remove(token);
                    }
                }
                TimerCommand::ScheduleWatchdog(dur) => {
                    if let Some(token) = self.watchdog_timer.take() {
                        loop_handle.remove(token);
                    }
                    let timer = Timer::from_duration(dur);
                    match loop_handle.insert_source(timer, |_, _, state| {
                        state.watchdog_timer = None;
                        state.handle_state_event(StateEvent::WatchdogTimeout);
                        calloop::timer::TimeoutAction::Drop
                    }) {
                        Ok(token) => self.watchdog_timer = Some(token),
                        Err(err) => {
                            eprintln!("[daemon] failed to schedule watchdog timer: {err}");
                        }
                    }
                }
            }
        }
    }

    fn open_preferences_subprocess(&mut self) {
        if let Some(child) = self.settings_child.as_mut() {
            match child.try_wait() {
                Ok(None) => return,
                Ok(Some(_)) | Err(_) => {
                    self.settings_child = None;
                }
            }
        }

        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(err) => {
                eprintln!("[daemon] failed to resolve current executable: {err}");
                return;
            }
        };

        match Command::new(exe)
            .args(["--config", self.config_manager.path(), "settings"])
            .spawn()
        {
            Ok(child) => self.settings_child = Some(child),
            Err(err) => eprintln!("[daemon] failed to spawn settings window: {err}"),
        }
    }

    pub fn reap_settings_child(&mut self) {
        if let Some(child) = self.settings_child.as_mut() {
            let _ = child.try_wait();
        }
    }
}
