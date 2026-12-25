use calloop::channel::Sender;
use ksni::TrayMethods;

use crate::dbus::DaemonEvent;

struct PressflowTray {
    tx: Sender<DaemonEvent>,
}

impl ksni::Tray for PressflowTray {
    fn id(&self) -> String {
        "pressflow".into()
    }

    fn title(&self) -> String {
        "pressflow".into()
    }

    fn icon_name(&self) -> String {
        "pressflow".into()
    }

    fn icon_theme_path(&self) -> String {
        dirs::data_dir()
            .map(|d| {
                d.join("icons")
                    .join("hicolor")
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_default()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![
            ksni::Icon {
                width: 32,
                height: 32,
                data: include_bytes!("../../../assets/icons/tray_32.argb").to_vec(),
            },
            ksni::Icon {
                width: 24,
                height: 24,
                data: include_bytes!("../../../assets/icons/tray_24.argb").to_vec(),
            },
            ksni::Icon {
                width: 22,
                height: 22,
                data: include_bytes!("../../../assets/icons/tray_22.argb").to_vec(),
            },
        ]
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        vec![
            StandardItem {
                label: "Open Which-Key HUD".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(DaemonEvent::ToggleHud);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Preferences & settings…".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(DaemonEvent::OpenPreferences);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Reload config.toml".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(DaemonEvent::ReloadConfig);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit pressflow".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(DaemonEvent::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

pub fn spawn_tray(tx: Sender<DaemonEvent>) {
    std::thread::spawn(move || {
        zbus::block_on(async move {
            let tray = PressflowTray { tx };
            match tray.spawn().await {
                Ok(_handle) => std::future::pending::<()>().await,
                Err(err) => eprintln!("Failed to spawn system tray: {err}"),
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ksni::Tray;

    #[test]
    fn test_pressflow_tray_properties() {
        let (tx, _rx) = calloop::channel::channel();
        let tray = PressflowTray { tx };
        assert_eq!(tray.id(), "pressflow");
        assert_eq!(tray.title(), "pressflow");
        assert_eq!(tray.icon_name(), "pressflow");
        assert_eq!(tray.icon_pixmap().len(), 3);
        assert_eq!(tray.icon_pixmap()[0].width, 32);
    }
}
