use std::{
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
};

pub const DEFAULT_CONFIG_TEMPLATE: &str = include_str!("../examples/config.example.toml");

#[derive(Debug)]
pub enum InitError {
    AlreadyExists(String),
    Io(io::Error),
}

impl fmt::Display for InitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyExists(path) => write!(
                f,
                "configuration file already exists at '{path}'; pass --force to overwrite"
            ),
            Self::Io(err) => write!(f, "failed to write configuration file: {err}"),
        }
    }
}

impl std::error::Error for InitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AlreadyExists(_) => None,
            Self::Io(err) => Some(err),
        }
    }
}

impl From<io::Error> for InitError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

pub fn init_config(path: &Path, force: bool) -> Result<(), InitError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    if force {
        fs::write(path, DEFAULT_CONFIG_TEMPLATE)?;
    } else {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|err| {
                if err.kind() == io::ErrorKind::AlreadyExists {
                    InitError::AlreadyExists(path.display().to_string())
                } else {
                    InitError::Io(err)
                }
            })?;
        file.write_all(DEFAULT_CONFIG_TEMPLATE.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "pressflow-init-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn default_template_is_valid() {
        let cfg = config::model::Config::parse_str(DEFAULT_CONFIG_TEMPLATE)
            .expect("embedded template must parse");
        let report = config::validate(&cfg);
        assert!(
            report.errors.is_empty(),
            "embedded template must have no validation errors: {:?}",
            report.errors
        );
    }

    #[test]
    fn init_creates_file_and_parent_dirs() {
        let dir = unique_temp_dir("create");
        let target = dir.join("nested/pressflow/config.toml");

        init_config(&target, false).expect("init should succeed");
        assert_eq!(
            fs::read_to_string(&target).expect("read created config"),
            DEFAULT_CONFIG_TEMPLATE
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn init_refuses_overwrite_without_force() {
        let dir = unique_temp_dir("no-overwrite");
        let target = dir.join("config.toml");
        fs::create_dir_all(&dir).expect("create dir");
        fs::write(&target, "existing").expect("seed file");

        let err = init_config(&target, false).expect_err("must refuse overwrite");
        assert!(matches!(err, InitError::AlreadyExists(_)));
        assert_eq!(fs::read_to_string(&target).unwrap(), "existing");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn init_overwrites_with_force() {
        let dir = unique_temp_dir("force");
        let target = dir.join("config.toml");
        fs::create_dir_all(&dir).expect("create dir");
        fs::write(&target, "existing").expect("seed file");

        init_config(&target, true).expect("init --force should succeed");
        assert_eq!(
            fs::read_to_string(&target).expect("read overwritten config"),
            DEFAULT_CONFIG_TEMPLATE
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
