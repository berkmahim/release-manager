use crate::projects::{ProjectKind, ProjectSnapshot, VersionPreview};
use crate::runner::{ActiveBuild, BuildRecord, BuildStatus};
use crate::tools::ToolEnvironment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseNotes {
    pub tr: String,
    pub en: String,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BuildPreparation {
    pub clean: bool,
    pub pub_get: bool,
    pub pod_install: bool,
}

impl Default for BuildPreparation {
    fn default() -> Self {
        Self {
            clean: false,
            pub_get: true,
            pod_install: false,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRecord {
    pub id: String,
    pub path: String,
    pub name: String,
    pub kind: ProjectKind,
    #[serde(default)]
    pub checklist: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub notes: BTreeMap<String, ReleaseNotes>,
    #[serde(default)]
    pub history: Vec<BuildRecord>,
    #[serde(default)]
    pub preparation: BuildPreparation,
}

impl ProjectRecord {
    pub fn new(snapshot: &ProjectSnapshot) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            path: snapshot.path.clone(),
            name: snapshot.name.clone(),
            kind: snapshot.kind,
            checklist: BTreeMap::new(),
            notes: BTreeMap::new(),
            history: Vec::new(),
            preparation: BuildPreparation::default(),
        }
    }
    pub fn set_step(&mut self, release_key: &str, step: &str, done: bool) -> Vec<String> {
        let checklist = self.checklist.entry(release_key.to_owned()).or_default();
        if !done {
            checklist.retain(|completed| completed != step);
        } else if !checklist.iter().any(|completed| completed == step) {
            checklist.push(step.to_owned());
        }
        checklist.clone()
    }
}

pub fn release_key(snapshot: &ProjectSnapshot) -> String {
    let has_version = |source: &&crate::projects::VersionSource| {
        source
            .version
            .as_ref()
            .is_some_and(|value| !value.is_empty())
    };
    let source = snapshot
        .version_sources
        .iter()
        .find(|source| source.editable && has_version(source))
        .or_else(|| {
            snapshot.version_sources.iter().find(|source| {
                snapshot.expo_managed && source.path == "app.json" && has_version(source)
            })
        })
        .or_else(|| snapshot.version_sources.iter().find(has_version));
    let Some(source) = source else {
        return "unversioned".into();
    };
    let version = source.version.as_deref().unwrap_or_default();
    match source
        .build_number
        .as_deref()
        .filter(|number| !number.is_empty())
    {
        Some(number) => format!("{version}+{number}"),
        None => version.into(),
    }
}

fn migrate_steps(completed: &mut Vec<String>) -> bool {
    let old = std::mem::take(completed);
    for step in &old {
        let replacements: &[&str] = match step.as_str() {
            "git" => &["prep_git"],
            "test" => &["prep_analyze", "prep_test"],
            "version" => &["ver_bump"],
            "android" => &["android_build"],
            "ios" => &["ios_build"],
            other => &[other],
        };
        for replacement in replacements {
            if !completed.iter().any(|value| value == replacement) {
                completed.push((*replacement).to_owned());
            }
        }
    }
    old != *completed
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceData {
    pub projects: Vec<ProjectRecord>,
    pub active_project_id: Option<String>,
}

impl WorkspaceData {
    pub fn project(&self, id: &str) -> Result<&ProjectRecord, String> {
        self.projects
            .iter()
            .find(|project| project.id == id)
            .ok_or_else(|| "Proje çalışma alanında bulunamadı.".into())
    }

    pub fn project_mut(&mut self, id: &str) -> Result<&mut ProjectRecord, String> {
        self.projects
            .iter_mut()
            .find(|project| project.id == id)
            .ok_or_else(|| "Proje çalışma alanında bulunamadı.".into())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    projects: Vec<ProjectRecord>,
    active_project_id: Option<String>,
    host: &'static str,
}

struct WorkspaceStore {
    path: PathBuf,
    data: WorkspaceData,
}

impl WorkspaceStore {
    fn open(path: PathBuf) -> Result<Self, String> {
        let mut data: WorkspaceData = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| {
                format!("Çalışma alanı okunamadı ({}): {error}", path.display())
            })?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => WorkspaceData::default(),
            Err(error) => return Err(format!("Çalışma alanı açılamadı: {error}")),
        };
        let mut recovered = false;
        for build in data
            .projects
            .iter_mut()
            .flat_map(|project| &mut project.history)
        {
            if build.status == BuildStatus::Running {
                build.status = BuildStatus::Interrupted;
                build.finished_at = Some(now());
                recovered = true;
            }
        }
        for steps in data
            .projects
            .iter_mut()
            .flat_map(|project| project.checklist.values_mut())
        {
            recovered |= migrate_steps(steps);
        }
        let store = Self { path, data };
        if recovered {
            store.save(&store.data)?;
        }
        Ok(store)
    }

    fn save(&self, data: &WorkspaceData) -> Result<(), String> {
        let parent = self
            .path
            .parent()
            .ok_or("Çalışma alanı klasörü bulunamadı.")?;
        let mut file = tempfile::NamedTempFile::new_in(parent)
            .map_err(|error| format!("Çalışma alanı dosyası oluşturulamadı: {error}"))?;
        serde_json::to_writer(&mut file, data)
            .map_err(|error| format!("Çalışma alanı yazılamadı: {error}"))?;
        file.flush()
            .and_then(|_| file.as_file().sync_all())
            .map_err(|error| format!("Çalışma alanı kaydedilemedi: {error}"))?;
        file.persist(&self.path)
            .map_err(|error| format!("Çalışma alanı güncellenemedi: {error}"))?;
        Ok(())
    }
}

pub struct Manager {
    store: Mutex<WorkspaceStore>,
    pub operation: Mutex<()>,
    pub active: Mutex<Option<ActiveBuild>>,
    pub previews: Mutex<BTreeMap<String, VersionPreview>>,
    pub env: ToolEnvironment,
}

impl Manager {
    pub fn new(app_data: &Path) -> Result<Self, String> {
        fs::create_dir_all(app_data)
            .map_err(|error| format!("Uygulama klasörü oluşturulamadı: {error}"))?;
        Ok(Self {
            store: Mutex::new(WorkspaceStore::open(app_data.join("workspace.json"))?),
            operation: Mutex::new(()),
            active: Mutex::new(None),
            previews: Mutex::new(BTreeMap::new()),
            env: ToolEnvironment::new(),
        })
    }

    pub fn workspace(&self) -> Result<Workspace, String> {
        let store = locked(&self.store)?;
        Ok(Workspace {
            projects: store.data.projects.clone(),
            active_project_id: store.data.active_project_id.clone(),
            host: std::env::consts::OS,
        })
    }

    pub fn project_path(&self, id: &str) -> Result<PathBuf, String> {
        let store = locked(&self.store)?;
        Ok(PathBuf::from(&store.data.project(id)?.path))
    }

    pub fn completed_steps(&self, project: &str, release_key: &str) -> Result<Vec<String>, String> {
        Ok(locked(&self.store)?
            .data
            .project(project)?
            .checklist
            .get(release_key)
            .cloned()
            .unwrap_or_default())
    }

    pub fn edit<T>(
        &self,
        update: impl FnOnce(&mut WorkspaceData) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut store = locked(&self.store)?;
        let mut next = store.data.clone();
        let result = update(&mut next)?;
        store.save(&next)?;
        store.data = next;
        Ok(result)
    }

    pub fn ensure_project_idle(&self, project_id: &str) -> Result<(), String> {
        if locked(&self.active)?
            .as_ref()
            .is_some_and(|build| build.is_for(project_id))
        {
            return Err("Bu projede çalışan işlem tamamlanana kadar bekleyin.".into());
        }
        Ok(())
    }
}

pub fn locked<T>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>, String> {
    mutex
        .lock()
        .map_err(|_| "Çalışma alanı kilitlenemedi.".into())
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
