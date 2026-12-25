use std::time::Duration;

use config::key_binding::{KeyBinding, KeyCode};
use config::model::{ActionOptions, Config};

use crate::backend::{InputEvent, KeyboardMode};
use crate::state::{SessionState, StateEffect, StateEvent, StateMachine};

fn sample_config() -> Config {
    toml::from_str(
        r#"
[behavior]
cheatsheet_delay_ms = 0
auto_close = true
key_repeat_suppression = true
watchdog_timeout_secs = 5

[keys]
t = ["cmd:alacritty", "Terminal"]
x = ["cmd:reboot", "Reboot", { ask = true }]
s = ["cmd:xdg-open https://example.com/?q={input:Search}", "Search"]
c = ["cmd:rm {input:File}", "Delete", { ask = true }]
v = ["cmd:wpctl set-volume @DEFAULT_SINK@ 5%+", "Vol+", { repeatable = true }]

[keys.w]
label = "Window"
f = ["cmd:toggle-float", "Float"]
"#,
    )
    .unwrap()
}

fn key_press(binding: KeyBinding) -> StateEvent {
    StateEvent::Input(InputEvent::KeyPress {
        binding,
        text: None,
        is_repeat: false,
    })
}

fn key_repeat(binding: KeyBinding) -> StateEvent {
    StateEvent::Input(InputEvent::KeyPress {
        binding,
        text: None,
        is_repeat: true,
    })
}

#[test]
fn navigate_group_back_and_close() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();

    sm.handle(StateEvent::Open, &cfg);
    assert!(sm.is_active());

    sm.handle(key_press(KeyBinding::char('w')), &cfg);
    assert_eq!(sm.current_path(), &[KeyBinding::char('w')]);

    sm.handle(key_press(KeyBinding::backspace()), &cfg);
    assert!(sm.current_path().is_empty());
    assert!(sm.is_active());

    let effects = sm.handle(key_press(KeyBinding::escape()), &cfg);
    assert!(!sm.is_active());
    assert!(effects.contains(&StateEffect::HideHud));
    assert!(effects.contains(&StateEffect::SetKeyboardMode(KeyboardMode::None)));
}

#[test]
fn invalid_key_sets_error_and_keeps_hud_open() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    sm.handle(key_press(KeyBinding::char('z')), &cfg);
    assert!(sm.is_active());
    match sm.state() {
        SessionState::Active { last_error, .. } => {
            assert!(last_error.as_deref().unwrap().contains("z"));
        }
        other => panic!("expected Active, got {other:?}"),
    }
}

#[test]
fn ask_action_confirm_and_cancel() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    sm.handle(key_press(KeyBinding::char('x')), &cfg);
    assert!(matches!(sm.state(), SessionState::Confirm { .. }));

    sm.handle(key_press(KeyBinding::char('n')), &cfg);
    assert!(matches!(sm.state(), SessionState::Active { .. }));

    sm.handle(key_press(KeyBinding::char('x')), &cfg);
    let effects = sm.handle(key_press(KeyBinding::char('y')), &cfg);
    assert!(!sm.is_active());
    assert!(effects.iter().any(|e| matches!(
        e,
        StateEffect::ExecuteAction { action, input: None } if action.command == "cmd:reboot"
    )));
}

#[test]
fn input_and_confirm_combined_flow() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    sm.handle(key_press(KeyBinding::char('c')), &cfg);
    match sm.state() {
        SessionState::Input { prompt, .. } => assert_eq!(prompt, "File"),
        other => panic!("expected Input, got {other:?}"),
    }

    sm.handle(StateEvent::InputSubmitted("notes.txt".into()), &cfg);
    match sm.state() {
        SessionState::Confirm { input, .. } => {
            assert_eq!(input.as_deref(), Some("notes.txt"));
        }
        other => panic!("expected Confirm, got {other:?}"),
    }

    let effects = sm.handle(
        key_press(KeyBinding::new(Default::default(), KeyCode::Enter)),
        &cfg,
    );
    assert!(effects.iter().any(|e| matches!(
        e,
        StateEffect::ExecuteAction { action, input }
            if action.options == ActionOptions { ask: true, ..Default::default() }
            && input.as_deref() == Some("notes.txt")
    )));
}

#[test]
fn repeatable_action_allows_key_repeat_and_exits_on_escape() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    let v = KeyBinding::char('v');
    let effects = sm.handle(key_press(v.clone()), &cfg);
    assert!(matches!(sm.state(), SessionState::Repeat { .. }));
    assert!(effects
        .iter()
        .any(|e| matches!(e, StateEffect::ExecuteAction { .. })));

    let repeat_effects = sm.handle(key_repeat(v), &cfg);
    assert!(repeat_effects
        .iter()
        .any(|e| matches!(e, StateEffect::ExecuteAction { .. })));

    let exit_effects = sm.handle(key_press(KeyBinding::escape()), &cfg);
    assert!(!sm.is_active());
    assert!(exit_effects.contains(&StateEffect::HideHud));
}

#[test]
fn cheatsheet_delay_and_watchdog_timeout() {
    let mut cfg = sample_config();
    cfg.behavior.cheatsheet_delay_ms = 500;
    let mut sm = StateMachine::new();

    let effects = sm.handle(StateEvent::Open, &cfg);
    assert!(effects.contains(&StateEffect::ScheduleCheatsheetTimer(
        Duration::from_millis(500)
    )));
    assert!(matches!(
        sm.state(),
        SessionState::Active {
            cheatsheet_visible: false,
            ..
        }
    ));

    sm.handle(StateEvent::CheatsheetTimeout, &cfg);
    assert!(matches!(
        sm.state(),
        SessionState::Active {
            cheatsheet_visible: true,
            ..
        }
    ));

    let wd_effects = sm.handle(StateEvent::WatchdogTimeout, &cfg);
    assert!(!sm.is_active());
    assert!(wd_effects.contains(&StateEffect::SetKeyboardMode(KeyboardMode::None)));
}

#[test]
fn repeat_mode_ignores_other_key_repeat_without_desync() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    sm.handle(key_press(KeyBinding::char('v')), &cfg);
    assert!(matches!(sm.state(), SessionState::Repeat { .. }));

    let effects = sm.handle(key_repeat(KeyBinding::char('t')), &cfg);
    assert!(effects.is_empty());
    assert!(matches!(sm.state(), SessionState::Repeat { .. }));
}

#[test]
fn input_mode_cancels_watchdog_timer() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    let effects = sm.handle(key_press(KeyBinding::char('s')), &cfg);
    assert!(matches!(sm.state(), SessionState::Input { .. }));
    assert!(effects.contains(&StateEffect::CancelWatchdogTimer));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, StateEffect::ScheduleWatchdogTimer(_)))
    );
}

#[test]
fn confirm_ignores_modified_keys() {
    use config::key_binding::KeyModifiers;

    let cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);
    sm.handle(key_press(KeyBinding::char('x')), &cfg);
    assert!(matches!(sm.state(), SessionState::Confirm { .. }));

    let ctrl_y = KeyBinding::new(
        KeyModifiers {
            ctrl: true,
            ..Default::default()
        },
        KeyCode::Char('y'),
    );
    let alt_enter = KeyBinding::new(
        KeyModifiers {
            alt: true,
            ..Default::default()
        },
        KeyCode::Enter,
    );
    assert!(sm.handle(key_press(ctrl_y), &cfg).is_empty());
    assert!(sm.handle(key_press(alt_enter), &cfg).is_empty());
    assert!(matches!(sm.state(), SessionState::Confirm { .. }));
}

#[test]
fn cheatsheet_hidden_stays_hidden_after_cancel_and_opens_on_question_mark() {
    let mut cfg = sample_config();
    cfg.behavior.cheatsheet_hidden = true;
    let mut sm = StateMachine::new();

    sm.handle(StateEvent::Open, &cfg);
    assert!(matches!(
        sm.state(),
        SessionState::Active {
            cheatsheet_visible: false,
            ..
        }
    ));

    sm.handle(key_press(KeyBinding::char('x')), &cfg);
    sm.handle(key_press(KeyBinding::char('n')), &cfg);
    assert!(matches!(
        sm.state(),
        SessionState::Active {
            cheatsheet_visible: false,
            ..
        }
    ));

    sm.handle(key_press(KeyBinding::char('s')), &cfg);
    sm.handle(StateEvent::InputCancelled, &cfg);
    assert!(matches!(
        sm.state(),
        SessionState::Active {
            cheatsheet_visible: false,
            ..
        }
    ));

    sm.handle(key_press(KeyBinding::char('?')), &cfg);
    assert!(matches!(
        sm.state(),
        SessionState::Active {
            cheatsheet_visible: true,
            ..
        }
    ));
}

#[test]
fn open_at_validates_path() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();

    let bad = sm.handle(StateEvent::OpenAt(vec![KeyBinding::char('z')]), &cfg);
    assert!(bad.is_empty());
    assert!(!sm.is_active());

    let ok = sm.handle(StateEvent::OpenAt(vec![KeyBinding::char('w')]), &cfg);
    assert!(sm.is_active());
    assert_eq!(sm.current_path(), &[KeyBinding::char('w')]);
    assert!(ok.contains(&StateEffect::RenderHud));
}

#[test]
fn sticky_mode_and_surface_closed() {
    let mut cfg = sample_config();
    cfg.behavior.auto_close = false;
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    let effects = sm.handle(key_press(KeyBinding::char('t')), &cfg);
    assert!(sm.is_active());
    assert!(effects.contains(&StateEffect::RenderHud));

    let close_effects = sm.handle(StateEvent::Input(InputEvent::SurfaceClosed), &cfg);
    assert!(!sm.is_active());
    assert!(close_effects.contains(&StateEffect::HideHud));
}

#[test]
fn cancel_confirm_and_input_reschedule_cheatsheet_timer_when_delay_set() {
    let mut cfg = sample_config();
    cfg.behavior.cheatsheet_delay_ms = 500;
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    sm.handle(key_press(KeyBinding::char('x')), &cfg);
    let cancel_confirm = sm.handle(key_press(KeyBinding::char('n')), &cfg);
    assert!(cancel_confirm.contains(&StateEffect::ScheduleCheatsheetTimer(
        Duration::from_millis(500)
    )));

    sm.handle(key_press(KeyBinding::char('s')), &cfg);
    let cancel_input = sm.handle(StateEvent::InputCancelled, &cfg);
    assert!(cancel_input.contains(&StateEffect::ScheduleCheatsheetTimer(
        Duration::from_millis(500)
    )));
}

#[test]
fn question_mark_when_cheatsheet_visible_is_ignored() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    let effects = sm.handle(key_press(KeyBinding::char('?')), &cfg);
    assert!(effects.is_empty());
    assert!(matches!(
        sm.state(),
        SessionState::Active {
            cheatsheet_visible: true,
            last_error: None,
            ..
        }
    ));
}

#[test]
fn toggle_and_close_when_idle() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();

    assert!(sm.handle(StateEvent::Close, &cfg).is_empty());

    sm.handle(StateEvent::Toggle, &cfg);
    assert!(sm.is_active());

    sm.handle(StateEvent::Toggle, &cfg);
    assert!(!sm.is_active());
}

#[test]
fn repeat_mode_exit_on_other_key_and_escape_in_sticky() {
    let mut cfg = sample_config();
    cfg.behavior.auto_close = false;
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    sm.handle(key_press(KeyBinding::char('v')), &cfg);
    assert!(matches!(sm.state(), SessionState::Repeat { .. }));

    sm.handle(key_press(KeyBinding::escape()), &cfg);
    assert!(matches!(sm.state(), SessionState::Active { .. }));

    sm.handle(key_press(KeyBinding::char('v')), &cfg);
    let effects = sm.handle(key_press(KeyBinding::char('w')), &cfg);
    assert_eq!(sm.current_path(), &[KeyBinding::char('w')]);
    assert!(effects.contains(&StateEffect::RenderHud));
}

#[test]
fn input_submit_without_ask_executes_immediately() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    sm.handle(key_press(KeyBinding::char('s')), &cfg);
    let effects = sm.handle(StateEvent::InputSubmitted("rust".into()), &cfg);
    assert!(!sm.is_active());
    assert!(effects.iter().any(|e| matches!(
        e,
        StateEffect::ExecuteAction { action, input }
            if action.command.contains("{input:Search}")
            && input.as_deref() == Some("rust")
    )));
}

#[test]
fn key_repeat_suppression_in_active_and_confirm() {
    let mut cfg = sample_config();
    let mut sm = StateMachine::new();
    sm.handle(StateEvent::Open, &cfg);

    assert!(sm.handle(key_repeat(KeyBinding::char('t')), &cfg).is_empty());

    sm.handle(key_press(KeyBinding::char('x')), &cfg);
    assert!(sm.handle(key_repeat(KeyBinding::char('y')), &cfg).is_empty());

    cfg.behavior.key_repeat_suppression = false;
    let effects = sm.handle(key_repeat(KeyBinding::char('y')), &cfg);
    assert!(effects.iter().any(|e| matches!(e, StateEffect::ExecuteAction { .. })));
}

#[test]
fn open_at_rejects_action_leaf_and_watchdog_clamps_zero() {
    let mut cfg = sample_config();
    cfg.behavior.watchdog_timeout_secs = 0;
    let mut sm = StateMachine::new();

    assert!(sm.handle(StateEvent::OpenAt(vec![KeyBinding::char('t')]), &cfg).is_empty());
    let effects = sm.handle(StateEvent::Open, &cfg);
    assert!(effects.contains(&StateEffect::ScheduleWatchdogTimer(Duration::from_secs(1))));
}

#[test]
fn ignored_events_return_empty() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();

    assert!(sm.handle(key_press(KeyBinding::char('t')), &cfg).is_empty());
    assert!(sm.handle(StateEvent::InputSubmitted("x".into()), &cfg).is_empty());
    assert!(sm.handle(StateEvent::InputCancelled, &cfg).is_empty());
    assert!(sm.handle(StateEvent::CheatsheetTimeout, &cfg).is_empty());
}
