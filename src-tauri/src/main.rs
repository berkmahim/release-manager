#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod builds;
mod git;
mod projects;
mod runner;
mod tools;
mod workspace;

use builds::{BuildOptions, Target};
use projects::{Platform, ProjectSnapshot, VersionPreview};
use runner::{ActiveBuild, BuildRecord};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager as _, RunEvent, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;
use tools::Check;
use uuid::Uuid;
use workspace::{
    locked, release_key, BuildPreparation, Manager, ProjectRecord, ReleaseNotes, Workspace,
};

#[derive(Serialize)]
struct ProjectDetails {
    snapshot: ProjectSnapshot,
    git: git::GitInfo,
    targets: Vec<Target>,
    checks: Vec<Check>,
}

impl ProjectDetails {
    fn new(manager: &Manager, root: &Path, snapshot: ProjectSnapshot) -> Self {
        let (targets, checks) = builds::describe(&manager.env, root, &snapshot);
        let git = git::inspect(&manager.env, root);
        Self {
            snapshot,
            git,
            targets,
            checks,
        }
    }
}

async fn background<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| format!("İşlem tamamlanamadı: {error}"))?
}

fn project_root(path: impl AsRef<Path>) -> Result<PathBuf, String> {
    let input = path.as_ref();
    if !input.is_absolute() || !input.is_dir() {
        return Err("Proje klasörüne erişilemiyor.".into());
    }
    let resolved = dunce::canonicalize(input)
        .map_err(|error| format!("Proje klasörüne erişilemiyor: {error}"))?;
    if resolved.to_str().is_none() {
        return Err("Proje klasörü yolu Unicode olmalıdır.".into());
    }
    Ok(resolved)
}

#[tauri::command]
fn workspace(manager: State<'_, Manager>) -> Result<Workspace, String> {
    manager.workspace()
}

#[tauri::command]
async fn add_project(app: AppHandle, path: String) -> Result<Workspace, String> {
    background(move || {
        let manager = app.state::<Manager>();
        let _operation = locked(&manager.operation)?;
        let root = project_root(path)?;
        let snapshot = projects::inspect_project(&root)?;
        manager.edit(|workspace| {
            let entry = workspace
                .projects
                .iter()
                .find(|project| Path::new(&project.path) == root);
            let id = if let Some(project) = entry {
                project.id.clone()
            } else {
                let project = ProjectRecord::new(&snapshot);
                let id = project.id.clone();
                workspace.projects.push(project);
                id
            };
            workspace.active_project_id = Some(id);
            Ok(())
        })?;
        manager.workspace()
    })
    .await
}

#[tauri::command]
fn select_project(manager: State<'_, Manager>, project_id: String) -> Result<Workspace, String> {
    manager.edit(|workspace| {
        workspace.project(&project_id)?;
        workspace.active_project_id = Some(project_id);
        Ok(())
    })?;
    manager.workspace()
}

#[tauri::command]
fn remove_project(manager: State<'_, Manager>, project_id: String) -> Result<Workspace, String> {
    let _operation = locked(&manager.operation)?;
    manager.ensure_project_idle(&project_id)?;
    manager.edit(|workspace| {
        workspace.project(&project_id)?;
        workspace
            .projects
            .retain(|project| project.id != project_id);
        if workspace.active_project_id.as_deref() == Some(&project_id) {
            workspace.active_project_id =
                workspace.projects.first().map(|project| project.id.clone());
        }
        Ok(())
    })?;
    locked(&manager.previews)?.remove(&project_id);
    manager.workspace()
}

#[tauri::command]
async fn project_details(app: AppHandle, project_id: String) -> Result<ProjectDetails, String> {
    background(move || {
        let manager = app.state::<Manager>();
        let root = project_root(manager.project_path(&project_id)?)?;
        let snapshot = projects::inspect_project(&root)?;
        Ok(ProjectDetails::new(&manager, &root, snapshot))
    })
    .await
}

#[tauri::command]
async fn preview_version(
    app: AppHandle,
    project_id: String,
    version: String,
    build_number: Option<String>,
) -> Result<VersionPreview, String> {
    background(move || {
        let manager = app.state::<Manager>();
        let _operation = locked(&manager.operation)?;
        manager.ensure_project_idle(&project_id)?;
        locked(&manager.previews)?.remove(&project_id);
        let root = project_root(manager.project_path(&project_id)?)?;
        let preview = projects::preview_version(
            &root,
            version.trim(),
            build_number.as_deref().unwrap_or_default().trim(),
        )?;
        locked(&manager.previews)?.insert(project_id, preview.clone());
        Ok(preview)
    })
    .await
}

#[tauri::command]
async fn apply_version(app: AppHandle, project_id: String) -> Result<ProjectDetails, String> {
    background(move || {
        let manager = app.state::<Manager>();
        let _operation = locked(&manager.operation)?;
        manager.ensure_project_idle(&project_id)?;
        let root = project_root(manager.project_path(&project_id)?)?;
        let preview = locked(&manager.previews)?
            .remove(&project_id)
            .ok_or("Önce değişiklikleri önizleyin.")?;
        let mut snapshot = projects::apply_version(&root, &preview)?;
        if let Err(error) = manager.edit(|workspace| {
            workspace
                .project_mut(&project_id)?
                .set_step(&release_key(&snapshot), "ver_bump", true);
            Ok(())
        }) {
            snapshot.warnings.push(format!(
                "Sürüm yazıldı. Rehber adımı kaydedilemedi: {error}"
            ));
        }
        Ok(ProjectDetails::new(&manager, &root, snapshot))
    })
    .await
}

#[tauri::command]
fn save_checklist(
    manager: State<'_, Manager>,
    project_id: String,
    release_key: String,
    completed: Vec<String>,
) -> Result<(), String> {
    manager.edit(|workspace| {
        workspace
            .project_mut(&project_id)?
            .checklist
            .insert(release_key, completed);
        Ok(())
    })
}

#[tauri::command]
fn checklist_steps(
    manager: State<'_, Manager>,
    project_id: String,
    release_key: String,
) -> Result<Vec<String>, String> {
    manager.completed_steps(&project_id, &release_key)
}

#[tauri::command]
fn set_checklist_step(
    manager: State<'_, Manager>,
    project_id: String,
    release_key: String,
    step: String,
    done: bool,
) -> Result<Vec<String>, String> {
    manager.edit(|workspace| {
        Ok(workspace
            .project_mut(&project_id)?
            .set_step(&release_key, &step, done))
    })
}

#[tauri::command]
fn save_preparation(
    manager: State<'_, Manager>,
    project_id: String,
    preparation: BuildPreparation,
) -> Result<(), String> {
    manager.edit(|workspace| {
        workspace.project_mut(&project_id)?.preparation = preparation;
        Ok(())
    })
}

#[tauri::command]
fn save_notes(
    manager: State<'_, Manager>,
    project_id: String,
    release_key: String,
    notes: ReleaseNotes,
) -> Result<(), String> {
    manager.edit(|workspace| {
        workspace
            .project_mut(&project_id)?
            .notes
            .insert(release_key, notes);
        Ok(())
    })
}

#[tauri::command]
async fn generate_notes(app: AppHandle, project_id: String) -> Result<ReleaseNotes, String> {
    background(move || {
        let manager = app.state::<Manager>();
        let root = project_root(manager.project_path(&project_id)?)?;
        let snapshot = projects::inspect_project(&root)?;
        git::notes(&manager.env, &root, &snapshot)
    })
    .await
}

#[tauri::command]
async fn create_tag(app: AppHandle, project_id: String, tag: String) -> Result<(), String> {
    background(move || {
        let manager = app.state::<Manager>();
        let _operation = locked(&manager.operation)?;
        manager.ensure_project_idle(&project_id)?;
        let root = project_root(manager.project_path(&project_id)?)?;
        git::create_tag(&manager.env, &root, &tag)
    })
    .await
}

fn queue_job(
    app: &AppHandle,
    manager: &Manager,
    active: &mut Option<ActiveBuild>,
    record: BuildRecord,
    steps: Vec<builds::Step>,
    release_commit: Option<git::ReleaseCommit>,
) -> Result<BuildRecord, String> {
    runner::remember_start(manager, &record)?;
    *active = Some(ActiveBuild::new(record.clone()));
    let id = record.id.clone();
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || runner::run(app, id, steps, release_commit));
    Ok(record)
}

#[tauri::command]
async fn start_build(
    app: AppHandle,
    project_id: String,
    target_id: String,
    options: BuildOptions,
) -> Result<BuildRecord, String> {
    background(move || {
        let manager = app.state::<Manager>();
        let _operation = locked(&manager.operation)?;
        let mut active = locked(&manager.active)?;
        if active.is_some() {
            return Err("Önce çalışan işlemin tamamlanmasını bekleyin.".into());
        }
        let root = project_root(manager.project_path(&project_id)?)?;
        let snapshot = projects::inspect_project(&root)?;
        let id = Uuid::new_v4().to_string();
        let (target, steps) =
            builds::plan(&manager.env, &root, &snapshot, &target_id, options, &id)?;
        let mut record = BuildRecord::new(id, project_id, target.id, target.label);
        record.release_key = Some(release_key(&snapshot));
        queue_job(&app, &manager, &mut active, record, steps, None)
    })
    .await
}

#[tauri::command]
async fn preview_release_commit(
    app: AppHandle,
    project_id: String,
) -> Result<git::CommitPreview, String> {
    background(move || {
        let manager = app.state::<Manager>();
        let root = project_root(manager.project_path(&project_id)?)?;
        let snapshot = projects::inspect_project(&root)?;
        git::preview_commit(&manager.env, &root, &snapshot)
    })
    .await
}

#[tauri::command]
async fn start_release_commit(
    app: AppHandle,
    project_id: String,
    stamp: String,
    tag: String,
) -> Result<BuildRecord, String> {
    background(move || {
        let manager = app.state::<Manager>();
        let _operation = locked(&manager.operation)?;
        let mut active = locked(&manager.active)?;
        if active.is_some() {
            return Err("Önce çalışan işlemin tamamlanmasını bekleyin.".into());
        }
        let root = project_root(manager.project_path(&project_id)?)?;
        let snapshot = projects::inspect_project(&root)?;
        let preview = git::preview_commit(&manager.env, &root, &snapshot)?;
        let job = git::ReleaseCommit::new(&manager.env, &root, preview, &stamp, tag)?;
        let mut record = BuildRecord::new(
            Uuid::new_v4().to_string(),
            project_id,
            "release-commit",
            "Sürüm commit’i ve Git etiketi",
        );
        record.release_key = Some(job.release_key().into());
        let steps = job.commit_step().into_iter().collect();
        queue_job(&app, &manager, &mut active, record, steps, Some(job))
    })
    .await
}

#[tauri::command]
fn cancel_build(manager: State<'_, Manager>, build_id: String) -> Result<(), String> {
    if let Some(build) = locked(&manager.active)?
        .as_mut()
        .filter(|build| build.record.id == build_id)
    {
        build.cancel();
    }
    Ok(())
}

#[tauri::command]
fn active_build(manager: State<'_, Manager>) -> Result<Option<BuildRecord>, String> {
    Ok(locked(&manager.active)?
        .as_ref()
        .map(|build| build.record.clone()))
}

#[tauri::command]
fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard()
        .write_text(text)
        .map_err(|error| format!("Panoya kopyalanamadı: {error}"))
}

fn artifact_path(manager: &Manager, project_id: &str, path: &str) -> Result<PathBuf, String> {
    let root = project_root(manager.project_path(project_id)?)?;
    let supplied = Path::new(path);
    let artifact = dunce::canonicalize(root.join(supplied))
        .map_err(|_| "Dosya bulunamadı. Projenin çıktı listesini yenileyin.")?;
    let allowed = projects::inspect_project(&root)?
        .artifacts
        .into_iter()
        .any(|item| {
            dunce::canonicalize(root.join(&item.path)).is_ok_and(|known| known == artifact)
        });
    if !artifact.starts_with(&root) || !allowed {
        return Err("Dosya bu projenin build çıktıları arasında bulunamadı.".into());
    }
    Ok(artifact)
}

#[tauri::command]
async fn reveal_artifact(app: AppHandle, project_id: String, path: String) -> Result<(), String> {
    background(move || {
        let artifact = artifact_path(&app.state::<Manager>(), &project_id, &path)?;
        app.opener()
            .reveal_item_in_dir(&artifact)
            .or_else(|_| {
                app.opener().open_path(
                    artifact
                        .parent()
                        .unwrap_or(&artifact)
                        .to_string_lossy()
                        .into_owned(),
                    None::<&str>,
                )
            })
            .map_err(|error| format!("Çıktı klasörü açılamadı: {error}"))
    })
    .await
}

#[tauri::command]
async fn open_artifact(app: AppHandle, project_id: String, path: String) -> Result<(), String> {
    background(move || {
        let artifact = artifact_path(&app.state::<Manager>(), &project_id, &path)?;
        app.opener()
            .open_path(artifact.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|error| format!("Çıktı açılamadı: {error}"))
    })
    .await
}

#[tauri::command]
fn open_store(app: AppHandle, platform: Platform) -> Result<(), String> {
    let url = match platform {
        Platform::Android => "https://play.google.com/console",
        Platform::Ios => "https://appstoreconnect.apple.com/",
    };
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| format!("Mağaza konsolu açılamadı: {error}"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ReleaseApp {
    Xcode,
    Transporter,
    TransporterStore,
}

#[tauri::command]
async fn open_release_app(app: AppHandle, application: ReleaseApp) -> Result<(), String> {
    background(move || {
        if matches!(application, ReleaseApp::TransporterStore) {
            return app
                .opener()
                .open_url(
                    "https://apps.apple.com/tr/app/transporter/id1450874784",
                    None::<&str>,
                )
                .map_err(|error| format!("Transporter sayfası açılamadı: {error}"));
        }
        if !cfg!(target_os = "macos") {
            return Err("Bu Apple uygulaması macOS gerektirir.".into());
        }
        let (name, args) = match application {
            ReleaseApp::Xcode => ("Xcode", ["-b", "com.apple.dt.Xcode"]),
            ReleaseApp::Transporter | ReleaseApp::TransporterStore => {
                ("Transporter", ["-a", "Transporter"])
            }
        };
        let status = std::process::Command::new("/usr/bin/open")
            .args(args)
            .output()
            .map_err(|error| format!("{name} açılamadı: {error}"))?;
        if status.status.success() {
            Ok(())
        } else {
            Err(format!(
                "{name} açılamadı. Uygulamanın kurulu olduğunu kontrol edin."
            ))
        }
    })
    .await
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(Manager::new(&data_dir).map_err(io::Error::other)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            workspace,
            add_project,
            select_project,
            remove_project,
            project_details,
            preview_version,
            apply_version,
            save_checklist,
            checklist_steps,
            set_checklist_step,
            save_preparation,
            save_notes,
            generate_notes,
            create_tag,
            start_build,
            preview_release_commit,
            start_release_commit,
            cancel_build,
            active_build,
            copy_text,
            reveal_artifact,
            open_artifact,
            open_store,
            open_release_app,
        ])
        .build(tauri::generate_context!())
        .expect("Release Manager could not start")
        .run(|app, event| {
            if matches!(event, RunEvent::Exit) {
                let manager = app.state::<Manager>();
                if let Ok(mut guard) = locked(&manager.active) {
                    if let Some(build) = guard.as_mut() {
                        build.cancel();
                    }
                };
            }
        });
}
