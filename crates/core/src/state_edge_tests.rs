use std::time::Duration;

use config::key_binding::KeyBinding;

use super::tests::{key_press, key_repeat, sample_config};
use crate::backend::InputEvent;
use crate::state::{SessionState, StateEffect, StateEvent, StateMachine};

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
    assert!(
        cancel_confirm.contains(&StateEffect::ScheduleCheatsheetTimer(
            Duration::from_millis(500)
        ))
    );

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

    assert!(
        sm.handle(key_repeat(KeyBinding::char('t')), &cfg)
            .is_empty()
    );

    sm.handle(key_press(KeyBinding::char('x')), &cfg);
    assert!(
        sm.handle(key_repeat(KeyBinding::char('y')), &cfg)
            .is_empty()
    );

    cfg.behavior.key_repeat_suppression = false;
    let effects = sm.handle(key_repeat(KeyBinding::char('y')), &cfg);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, StateEffect::ExecuteAction { .. }))
    );
}

#[test]
fn open_at_rejects_action_leaf_and_watchdog_clamps_zero() {
    let mut cfg = sample_config();
    cfg.behavior.watchdog_timeout_secs = 0;
    let mut sm = StateMachine::new();

    assert!(
        sm.handle(StateEvent::OpenAt(vec![KeyBinding::char('t')]), &cfg)
            .is_empty()
    );
    let effects = sm.handle(StateEvent::Open, &cfg);
    assert!(effects.contains(&StateEffect::ScheduleWatchdogTimer(Duration::from_secs(1))));
}

#[test]
fn ignored_events_return_empty() {
    let cfg = sample_config();
    let mut sm = StateMachine::new();

    assert!(sm.handle(key_press(KeyBinding::char('t')), &cfg).is_empty());
    assert!(
        sm.handle(StateEvent::InputSubmitted("x".into()), &cfg)
            .is_empty()
    );
    assert!(sm.handle(StateEvent::InputCancelled, &cfg).is_empty());
    assert!(sm.handle(StateEvent::CheatsheetTimeout, &cfg).is_empty());
}
