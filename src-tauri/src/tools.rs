use serde::Serialize;
use std::env;
use std::ffi::{OsStr, OsString};
#[cfg(unix)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

#[derive(Clone, Serialize)]
pub struct Check {
    pub label: String,
    pub detail: String,
    pub available: bool,
}

impl Check {
    pub fn tool(label: &str, path: Option<&Path>, missing: &str) -> Self {
        Self {
            label: label.into(),
            detail: path.map_or_else(|| missing.into(), |path| path.display().to_string()),
            available: path.is_some(),
        }
    }
}

pub struct ToolEnvironment {
    paths: OnceLock<Vec<PathBuf>>,
    home: Option<PathBuf>,
}

impl ToolEnvironment {
    pub fn new() -> Self {
        Self {
            paths: OnceLock::new(),
            home: env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(PathBuf::from),
        }
    }

    fn paths(&self) -> &[PathBuf] {
        self.paths.get_or_init(|| {
            let mut paths: Vec<_> = env::var_os("PATH")
                .iter()
                .flat_map(env::split_paths)
                .filter(|path| path.is_absolute())
                .collect();
            if let Some(root) = env::var_os("FLUTTER_ROOT") {
                paths.insert(0, PathBuf::from(root).join("bin"));
            }
            if let Some(home) = &self.home {
                paths.extend(
                    [
                        "development/flutter/bin",
                        "Developer/flutter/bin",
                        "flutter/bin",
                        ".local/bin",
                        ".volta/bin",
                        ".cargo/bin",
                    ]
                    .into_iter()
                    .map(|folder| home.join(folder))
                    .filter(|path| path.is_dir()),
                );
            }
            #[cfg(unix)]
            {
                paths.extend(
                    [
                        "/opt/homebrew/bin",
                        "/opt/homebrew/sbin",
                        "/usr/local/bin",
                        "/usr/local/sbin",
                        "/usr/bin",
                        "/bin",
                    ]
                    .into_iter()
                    .map(PathBuf::from),
                );
                let mut candidates: Vec<_> = self
                    .home
                    .as_deref()
                    .and_then(|home| fs::read_dir(home.join(".nvm/versions/node")).ok())
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|entry| {
                        let file_name = entry.file_name();
                        let version = file_name.to_str()?.strip_prefix('v')?;
                        let parts: Vec<_> = version
                            .split('.')
                            .map(str::parse::<u32>)
                            .collect::<Result<_, _>>()
                            .ok()?;
                        let bin = entry.path().join("bin");
                        bin.is_dir().then_some((parts, bin))
                    })
                    .collect();
                candidates.sort_unstable_by(|a, b| b.0.cmp(&a.0));
                paths.extend(candidates.into_iter().map(|(_, path)| path));
            }
            let mut seen = std::collections::HashSet::new();
            paths.retain(|path| seen.insert(path.clone()));
            paths
        })
    }

    pub fn find(&self, name: &str) -> Option<PathBuf> {
        self.paths().iter().find_map(|path| {
            #[cfg(windows)]
            {
                [".exe", ".cmd", ".bat"]
                    .iter()
                    .map(|extension| path.join(format!("{name}{extension}")))
                    .find(|candidate| candidate.is_file())
            }
            #[cfg(not(windows))]
            {
                let candidate = path.join(name);
                executable(&candidate).then_some(candidate)
            }
        })
    }

    pub fn flutter(&self, root: &Path) -> Option<PathBuf> {
        let bin = root.join(".fvm/flutter_sdk/bin").join(if cfg!(windows) {
            "flutter.bat"
        } else {
            "flutter"
        });
        executable(&bin)
            .then_some(bin)
            .or_else(|| self.find("flutter"))
    }

    pub fn android_sdk(&self) -> Option<PathBuf> {
        let configured = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
            .into_iter()
            .filter_map(env::var_os)
            .map(PathBuf::from)
            .find(|path| path.is_dir());
        configured.or_else(|| {
            let path = match env::consts::OS {
                "macos" => self.home.as_ref()?.join("Library/Android/sdk"),
                "windows" => PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Android/Sdk"),
                _ => self.home.as_ref()?.join("Android/Sdk"),
            };
            path.is_dir().then_some(path)
        })
    }

    pub fn java_home(&self) -> Option<PathBuf> {
        let java = if cfg!(windows) { "java.exe" } else { "java" };
        let configured = env::var_os("JAVA_HOME").map(PathBuf::from);
        if configured
            .as_ref()
            .is_some_and(|path| executable(&path.join("bin").join(java)))
        {
            return configured;
        }
        if self.find("java").is_some() && !cfg!(target_os = "macos") {
            return None;
        }
        let studio = match env::consts::OS {
            "macos" => PathBuf::from("/Applications/Android Studio.app/Contents/jbr/Contents/Home"),
            "windows" => {
                PathBuf::from(env::var_os("ProgramFiles")?).join("Android/Android Studio/jbr")
            }
            _ => PathBuf::from("/opt/android-studio/jbr"),
        };
        executable(&studio.join("bin").join(java)).then_some(studio)
    }

    pub fn java(&self) -> Option<PathBuf> {
        self.java_home()
            .map(|path| {
                path.join("bin")
                    .join(if cfg!(windows) { "java.exe" } else { "java" })
            })
            .or_else(|| {
                self.find("java").filter(|path| {
                    #[cfg(target_os = "macos")]
                    if path == Path::new("/usr/bin/java") {
                        return Command::new("/usr/libexec/java_home")
                            .output()
                            .is_ok_and(|output| output.status.success());
                    }
                    let _ = path;
                    true
                })
            })
    }

    pub fn xcode(&self) -> Option<PathBuf> {
        static XCODE: OnceLock<Option<PathBuf>> = OnceLock::new();
        XCODE
            .get_or_init(|| {
                if cfg!(target_os = "macos") {
                    let xcode = self.find("xcodebuild")?;
                    let status = self
                        .command(&xcode)
                        .arg("-version")
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .ok()?;
                    return status.success().then_some(xcode);
                }
                None
            })
            .clone()
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(program);
        if let Ok(path) = env::join_paths(self.paths()) {
            command.env("PATH", path);
        }
        if let Some(java) = self.java_home() {
            command.env("JAVA_HOME", java);
        }
        if env::var_os("ANDROID_HOME").is_none() && env::var_os("ANDROID_SDK_ROOT").is_none() {
            if let Some(sdk) = self.android_sdk() {
                command.env("ANDROID_HOME", sdk);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command.env("TERM", "dumb").env("NO_COLOR", "1");
        command
    }
}

pub fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.is_file()
}

pub fn arguments(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}
