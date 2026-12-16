use crate::builds::Step;
use crate::workspace::{locked, now, Manager};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager as _};

const LIVE_LINES: usize = 800;
const SAVED_LINES: usize = 300;
const SAVED_BUILDS: usize = 16;
const MAX_LINE_BYTES: usize = 4096;

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Interrupted,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum LineKind {
    Command,
    Stdout,
    Stderr,
    System,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct BuildLine {
    kind: LineKind,
    text: String,
    at: u64,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildRecord {
    pub id: String,
    pub project_id: String,
    pub target_id: String,
    pub label: String,
    pub started_at: u64,
    pub finished_at: Option<u64>,
    pub status: BuildStatus,
    pub lines: Vec<BuildLine>,
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub release_key: Option<String>,
}

impl BuildRecord {
    pub fn new(id: String, project_id: String, target_id: &str, label: &str) -> Self {
        Self {
            id,
            project_id,
            target_id: target_id.into(),
            label: label.into(),
            started_at: now(),
            finished_at: None,
            status: BuildStatus::Running,
            lines: Vec::new(),
            exit_code: None,
            release_key: None,
        }
    }

    fn without_lines(&self) -> Self {
        Self {
            id: self.id.clone(),
            project_id: self.project_id.clone(),
            target_id: self.target_id.clone(),
            label: self.label.clone(),
            started_at: self.started_at,
            finished_at: self.finished_at,
            status: self.status,
            lines: Vec::new(),
            exit_code: self.exit_code,
            release_key: self.release_key.clone(),
        }
    }
}

pub struct ActiveBuild {
    pub record: BuildRecord,
    cancelled: bool,
    process: Option<ProcessTree>,
}

impl ActiveBuild {
    pub fn new(record: BuildRecord) -> Self {
        Self {
            record,
            cancelled: false,
            process: None,
        }
    }

    pub fn is_for(&self, project_id: &str) -> bool {
        self.record.project_id == project_id
    }

    pub fn cancel(&mut self) {
        self.cancelled = true;
        if let Some(process) = &self.process {
            process.terminate();
        }
    }
}

#[derive(Clone, Serialize)]
struct BuildEvent {
    record: BuildRecord,
    line: Option<BuildLine>,
}

pub fn remember_start(manager: &Manager, record: &BuildRecord) -> Result<(), String> {
    manager.edit(|workspace| {
        let history = &mut workspace.project_mut(&record.project_id)?.history;
        history.insert(0, record.clone());
        history.truncate(SAVED_BUILDS);
        Ok(())
    })
}

pub fn run(
    app: AppHandle,
    build_id: String,
    steps: Vec<Step>,
    release_commit: Option<crate::git::ReleaseCommit>,
) {
    let manager = app.state::<Manager>();
    let mut status = BuildStatus::Succeeded;
    let mut exit_code = Some(0);

    let tag_step = release_commit
        .into_iter()
        .map(|commit| commit.tag_step(&manager.env));
    for step in steps.into_iter().map(Ok).chain(tag_step) {
        match step.and_then(|step| run_step(&app, &manager, &build_id, step)) {
            Ok(Some(exit)) if exit.success() => {}
            Ok(Some(exit)) => {
                status = BuildStatus::Failed;
                exit_code = exit.code();
                break;
            }
            Ok(None) => {
                status = BuildStatus::Cancelled;
                exit_code = None;
                break;
            }
            Err(error) => {
                log(
                    &app,
                    &build_id,
                    LineKind::System,
                    format!("Komut çalıştırılamadı: {error}"),
                );
                status = BuildStatus::Failed;
                exit_code = None;
                break;
            }
        }
    }

    let Ok(_operation) = locked(&manager.operation) else {
        return;
    };
    let Ok(mut active) = locked(&manager.active) else {
        return;
    };
    let Some(mut build) = active.take() else {
        return;
    };
    if build.cancelled {
        status = BuildStatus::Cancelled;
        exit_code = None;
    }
    build.record.status = status;
    build.record.finished_at = Some(now());
    build.record.exit_code = exit_code;
    let summary = match status {
        BuildStatus::Succeeded => "İşlem başarıyla tamamlandı.".to_owned(),
        BuildStatus::Cancelled => "İşlem iptal edildi.".to_owned(),
        _ => exit_code.map_or_else(
            || "İşlem tamamlanamadı.".to_owned(),
            |code| format!("İşlem hata koduyla sonlandı ({code})."),
        ),
    };
    build.record.lines.push(BuildLine {
        kind: LineKind::System,
        text: summary,
        at: now(),
    });

    if build.record.lines.len() > SAVED_LINES {
        build
            .record
            .lines
            .drain(..build.record.lines.len() - SAVED_LINES);
    }
    if let Err(error) = manager.edit(|workspace| {
        let project = workspace.project_mut(&build.record.project_id)?;
        let history = &mut project.history;
        let row = history
            .iter_mut()
            .find(|record| record.id == build_id)
            .ok_or("Build geçmişi kaydı bulunamadı.")?;
        *row = build.record.clone();
        if let Some(release_key) = build
            .record
            .release_key
            .as_deref()
            .filter(|_| status == BuildStatus::Succeeded)
        {
            let completed: &[&str] = match build.record.target_id.as_str() {
                "analyze" | "lint" | "android-lint" | "ios-analyze" => &["prep_analyze"],
                "test" | "android-test" | "ios-test" => &["prep_test"],
                "android-aab" => &["android_build"],
                "ios-ipa" | "ios-archive" => &["ios_build"],
                "both-release" => &["android_build", "ios_build"],
                "release-commit" => &["git_tag"],
                _ => &[],
            };
            for step in completed {
                project.set_step(release_key, step, true);
            }
        }
        Ok(())
    }) {
        build.record.lines.push(BuildLine {
            kind: LineKind::System,
            text: error,
            at: now(),
        });
    }
    drop(active);
    let _ = app.emit(
        "release://build",
        BuildEvent {
            record: build.record,
            line: None,
        },
    );
}

fn run_step(
    app: &AppHandle,
    manager: &Manager,
    build_id: &str,
    step: Step,
) -> Result<Option<std::process::ExitStatus>, String> {
    let command_text = std::iter::once(step.program.as_os_str())
        .chain(step.args.iter().map(|arg| arg.as_os_str()))
        .map(|arg| {
            let value = arg.to_string_lossy();
            if value.chars().any(char::is_whitespace) {
                format!("{value:?}")
            } else {
                value.into_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    log(
        app,
        build_id,
        LineKind::Command,
        format!("$ {command_text}"),
    );
    let mut child = {
        let mut active = locked(&manager.active)?;
        let build = active
            .as_mut()
            .filter(|build| !build.cancelled)
            .ok_or("İşlem iptal edildi.");
        let Ok(build) = build else { return Ok(None) };
        let mut command = manager.env.command(&step.program);
        command
            .args(step.args)
            .current_dir(step.directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        ProcessTree::prepare(&mut command);
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        match ProcessTree::attach(&child) {
            Ok(process) => build.process = Some(process),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.to_string());
            }
        }
        child
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let status = std::thread::scope(|scope| {
        scope.spawn(|| {
            if let Some(stdout) = stdout {
                stream(app, build_id, LineKind::Stdout, stdout);
            }
        });
        scope.spawn(|| {
            if let Some(stderr) = stderr {
                stream(app, build_id, LineKind::Stderr, stderr);
            }
        });
        loop {
            match child.try_wait() {
                Ok(None) => std::thread::sleep(Duration::from_millis(90)),
                result => {
                    if let Ok(mut active) = locked(&manager.active) {
                        if let Some(process) =
                            active.as_mut().and_then(|build| build.process.take())
                        {
                            process.terminate();
                        }
                    }
                    break result;
                }
            }
        }
    })
    .map_err(|error| error.to_string())?;
    if locked(&manager.active)?
        .as_ref()
        .is_some_and(|build| build.cancelled)
    {
        return Ok(None);
    }
    Ok(status)
}

fn stream(app: &AppHandle, build_id: &str, kind: LineKind, pipe: impl Read) {
    let mut reader = BufReader::new(pipe);
    let mut line = Vec::with_capacity(MAX_LINE_BYTES);
    while let Ok(bytes) = reader.fill_buf() {
        if bytes.is_empty() {
            break;
        }
        let end = bytes
            .iter()
            .position(|byte| *byte == b'\n' || *byte == b'\r');
        let count = end.unwrap_or(bytes.len()).min(MAX_LINE_BYTES - line.len());
        line.extend_from_slice(&bytes[..count]);
        let terminated = end == Some(count);
        if terminated || line.len() >= MAX_LINE_BYTES {
            if !line.is_empty() {
                log(app, build_id, kind, clean_text(&line));
            }
            line.clear();
        }
        reader.consume(count + usize::from(terminated));
    }
    if !line.is_empty() {
        log(app, build_id, kind, clean_text(&line));
    }
}

fn clean_text(bytes: &[u8]) -> String {
    static ANSI: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let ansi = ANSI.get_or_init(|| regex::Regex::new(r"\x1B\[[0-?]*[ -/]*[@-~]").unwrap());
    ansi.replace_all(&String::from_utf8_lossy(bytes), "")
        .chars()
        .filter(|character| !character.is_control() || *character == '\t')
        .collect()
}

fn log(app: &AppHandle, build_id: &str, kind: LineKind, text: String) {
    if text.trim().is_empty() {
        return;
    }
    let manager = app.state::<Manager>();
    if let Ok(mut active) = locked(&manager.active) {
        if let Some(build) = active.as_mut().filter(|build| build.record.id == build_id) {
            let line = BuildLine {
                kind,
                text,
                at: now(),
            };
            if build.record.lines.len() == LIVE_LINES {
                build.record.lines.drain(..100);
            }
            build.record.lines.push(line.clone());
            let _ = app.emit(
                "release://build",
                BuildEvent {
                    record: build.record.without_lines(),
                    line: Some(line),
                },
            );
        }
    };
}

#[cfg(unix)]
struct ProcessTree(i32);

#[cfg(unix)]
impl ProcessTree {
    fn prepare(command: &mut Command) {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }

    fn attach(child: &Child) -> io::Result<Self> {
        Ok(Self(child.id() as i32))
    }

    fn terminate(&self) {
        // A negative PID targets the dedicated process group created for this command.
        unsafe {
            libc::kill(-self.0, libc::SIGKILL);
        }
    }
}

#[cfg(windows)]
struct ProcessTree(usize);

#[cfg(windows)]
impl ProcessTree {
    fn prepare(_: &mut Command) {}

    fn attach(child: &Child) -> io::Result<Self> {
        use std::mem::{size_of, zeroed};
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Self(handle as usize);
            let mut options: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            options.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&options as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0
                || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0
            {
                // A short-lived command can already have finished before assignment.
                use windows_sys::Win32::Foundation::STILL_ACTIVE;
                use windows_sys::Win32::System::Threading::GetExitCodeProcess;
                let error = io::Error::last_os_error();
                let mut exit = STILL_ACTIVE as u32;
                if GetExitCodeProcess(child.as_raw_handle(), &mut exit) == 0
                    || exit == STILL_ACTIVE as u32
                {
                    return Err(error);
                }
            }
            Ok(job)
        }
    }

    fn terminate(&self) {
        // The job contains the command and the children it launched.
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0 as _, 1);
        }
    }
}

#[cfg(windows)]
impl Drop for ProcessTree {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0 as _);
        }
    }
}
