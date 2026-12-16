use crate::projects::ProjectSnapshot;
use crate::tools::ToolEnvironment;
use crate::workspace::ReleaseNotes;
use serde::Serialize;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitInfo {
    pub branch: Option<String>,
    pub dirty_count: usize,
    pub last_tag: Option<String>,
}

fn git_command(env: &ToolEnvironment, root: &Path) -> Option<Command> {
    let mut command = env.command(env.find("git")?);
    command
        .current_dir(root)
        .args(["-c", "core.fsmonitor=false"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    Some(command)
}

fn read(env: &ToolEnvironment, root: &Path, args: &[&str]) -> Option<String> {
    let output = git_command(env, root)?.args(args).output().ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_matches(['\r', '\n'])
            .to_owned()
    })
}

pub fn inspect(env: &ToolEnvironment, root: &Path) -> GitInfo {
    let branch = read(env, root, &["symbolic-ref", "--short", "HEAD"])
        .or_else(|| read(env, root, &["rev-parse", "--short", "HEAD"]));
    let dirty_count = read(
        env,
        root,
        &["status", "--porcelain=v1", "--ignore-submodules=dirty"],
    )
    .map_or(0, |status| status.lines().count());
    let last_tag = read(env, root, &["describe", "--abbrev=0", "--tags"]);
    GitInfo {
        branch,
        dirty_count,
        last_tag,
    }
}

pub fn notes(
    env: &ToolEnvironment,
    root: &Path,
    snapshot: &ProjectSnapshot,
) -> Result<ReleaseNotes, String> {
    let previous_tag = read(env, root, &["describe", "--abbrev=0", "--tags"]);
    let range = previous_tag
        .as_deref()
        .and_then(|tag| {
            read(
                env,
                root,
                &[
                    "rev-parse",
                    "--verify",
                    &format!("refs/tags/{tag}^{{commit}}"),
                ],
            )
        })
        .map(|commit| format!("{commit}..HEAD"));
    let log = match range {
        Some(range) => read(
            env,
            root,
            &["log", "--no-merges", "-60", "--format=%s", &range, "--"],
        ),
        None => read(
            env,
            root,
            &["log", "--no-merges", "-12", "--format=%s", "HEAD", "--"],
        ),
    }
    .ok_or("Projenin Git geçmişi okunamadı.")?;
    if log.is_empty() {
        return Err("Son release etiketinden sonra not oluşturacak commit bulunamadı.".into());
    }
    let changes = log
        .lines()
        .map(|subject| format!("- {subject}"))
        .collect::<Vec<_>>()
        .join("\n");
    let name = &snapshot.name;
    let version = snapshot
        .version_sources
        .iter()
        .find_map(|source| source.version.as_deref())
        .map(|version| format!(" v{version}"))
        .unwrap_or_default();
    Ok(ReleaseNotes {
        tr: format!("# {name}{version} yenilikleri\n\n{changes}"),
        en: format!("# What's new in {name}{version}\n\n{changes}"),
    })
}

fn validate_tag(env: &ToolEnvironment, root: &Path, tag: &str) -> Result<(), String> {
    if tag.is_empty()
        || tag.starts_with('-')
        || tag.len() > 160
        || read(
            env,
            root,
            &["check-ref-format", &format!("refs/tags/{tag}")],
        )
        .is_none()
    {
        return Err("Geçerli bir Git etiketi girin. Örnek v1.2.0".into());
    }
    Ok(())
}

pub fn create_tag(env: &ToolEnvironment, root: &Path, tag: &str) -> Result<(), String> {
    let tag = tag.trim();
    validate_tag(env, root, tag)?;
    let output = git_command(env, root)
        .ok_or("Git bulunamadı.")?
        .args(["tag", "--", tag])
        .output()
        .map_err(|error| format!("Git etiketi oluşturulamadı: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Git etiketi oluşturulamadı. {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitPreview {
    pub files: Vec<String>,
    release: String,
    head: String,
    pub message: String,
    pub stamp: String,
}

pub fn preview_commit(
    env: &ToolEnvironment,
    root: &Path,
    snapshot: &ProjectSnapshot,
) -> Result<CommitPreview, String> {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let release = crate::workspace::release_key(snapshot);
    if release == "unversioned" {
        return Err("Önce projenin sürümünü belirleyin.".into());
    }
    let head = read(env, root, &["rev-parse", "--verify", "HEAD"])
        .ok_or("Git deposunda etiketlenecek bir commit bulunamadı.")?;
    let mut paths: Vec<_> = snapshot
        .version_sources
        .iter()
        .filter(|source| source.editable)
        .map(|source| source.path.as_str())
        .collect();
    paths.sort_unstable();
    paths.dedup();
    let diff = |args: &[&str], paths: &[&str]| -> Result<Vec<u8>, String> {
        let output = git_command(env, root)
            .ok_or("Git bulunamadı.")?
            .args([
                "--literal-pathspecs",
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
            ])
            .args(args)
            .args([&head, "--"])
            .args(paths)
            .output()
            .map_err(|error| format!("Sürüm dosyaları okunamadı: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "Git değişiklikleri okunamadı. {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(output.stdout)
    };
    let mut files = Vec::new();
    let mut changes = Vec::new();
    if !paths.is_empty() {
        // Run diff from the selected project so paths also work inside monorepos.
        let names = diff(
            &["--name-only", "-z", "--relative", "--diff-filter=AM"],
            &paths,
        )?;
        let names = String::from_utf8(names).map_err(|_| "Bir sürüm dosyasının yolu okunamadı.")?;
        files = names.split_terminator('\0').map(str::to_owned).collect();
        files.sort_unstable();
        if !files.is_empty() {
            changes = diff(
                &["--binary", "--relative"],
                &files.iter().map(String::as_str).collect::<Vec<_>>(),
            )?;
        }
    }
    let mut fingerprint = DefaultHasher::new();
    (&head, &release, &files, &changes).hash(&mut fingerprint);
    let stamp = format!("{:016x}", fingerprint.finish());
    let message = format!("release: v{release}");
    Ok(CommitPreview {
        files,
        release,
        head,
        message,
        stamp,
    })
}

pub struct ReleaseCommit {
    program: std::path::PathBuf,
    root: std::path::PathBuf,
    preview: CommitPreview,
    tag: String,
}

impl ReleaseCommit {
    pub fn new(
        env: &ToolEnvironment,
        root: &Path,
        preview: CommitPreview,
        stamp: &str,
        tag: String,
    ) -> Result<Self, String> {
        if preview.stamp != stamp {
            return Err(
                "Git dalı veya sürüm dosyaları önizlemeden sonra değişti. Yeniden önizleyin."
                    .into(),
            );
        }
        let tag = tag.trim();
        validate_tag(env, root, tag)?;
        let reference = format!("refs/tags/{tag}");
        if read(env, root, &["show-ref", "--verify", "--quiet", &reference]).is_some() {
            return Err(format!("Git etiketi zaten var: {tag}"));
        }
        Ok(Self {
            program: env.find("git").ok_or("Git bulunamadı.")?,
            root: root.to_owned(),
            preview,
            tag: tag.into(),
        })
    }

    pub fn release_key(&self) -> &str {
        &self.preview.release
    }

    pub fn commit_step(&self) -> Option<crate::builds::Step> {
        if self.preview.files.is_empty() {
            return None;
        }
        let mut args = crate::tools::arguments(&[
            "-c",
            "core.fsmonitor=false",
            "--literal-pathspecs",
            "commit",
            "--only",
            "-m",
            &self.preview.message,
            "--",
        ]);
        args.extend(self.preview.files.iter().map(std::ffi::OsString::from));
        Some(crate::builds::Step {
            program: self.program.clone(),
            args,
            directory: self.root.clone(),
        })
    }

    pub fn tag_step(self, env: &ToolEnvironment) -> Result<crate::builds::Step, String> {
        let current = read(
            env,
            &self.root,
            &["log", "-1", "--format=%H%n%P%n%s", "HEAD"],
        )
        .ok_or("Etiketlenecek Git commit’i okunamadı.")?;
        let mut lines = current.lines();
        let commit = lines
            .next()
            .ok_or("Etiketlenecek Git commit’i okunamadı.")?;
        let parents = lines.next().unwrap_or_default();
        let message = lines.next().unwrap_or_default();
        let matches = if self.preview.files.is_empty() {
            commit == self.preview.head
        } else {
            parents == self.preview.head && message == self.preview.message
        };
        if !matches {
            return Err(
                "Git HEAD değişti. Commit’i kontrol edip etiketi yeniden oluşturun.".into(),
            );
        }
        let args = crate::tools::arguments(&["tag", "--", &self.tag, commit]);
        Ok(crate::builds::Step {
            program: self.program,
            args,
            directory: self.root,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn release_commit_in_a_subfolder_keeps_unrelated_staged_edits() {
        let fixture = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(fixture.path()).unwrap();
        let env = ToolEnvironment::new();
        let repo_git = |args: &[&str]| {
            let result = git_command(&env, &root)
                .unwrap()
                .args(args)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            String::from_utf8(result.stdout).unwrap()
        };
        let run_step = |step: crate::builds::Step| {
            let result = env
                .command(&step.program)
                .args(&step.args)
                .current_dir(&step.directory)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        };
        repo_git(&["init", "-q"]);
        repo_git(&["config", "user.name", "Release fixture"]);
        repo_git(&["config", "user.email", "release@example.invalid"]);
        repo_git(&["config", "commit.gpgsign", "false"]);
        repo_git(&["config", "tag.gpgSign", "false"]);

        let app = root.join("my app");
        fs::create_dir(&app).unwrap();
        let version = |value| {
            format!(
                "name: example\nversion: {value}\ndependencies:\n  flutter:\n    sdk: flutter\n"
            )
        };
        fs::write(app.join("pubspec.yaml"), version("1.0.0+1")).unwrap();
        fs::write(root.join("unrelated.txt"), "initial").unwrap();
        repo_git(&["add", "--", "my app/pubspec.yaml", "unrelated.txt"]);
        repo_git(&["commit", "-qm", "Initial"]);
        fs::write(root.join("unrelated.txt"), "keep staged").unwrap();
        repo_git(&["add", "--", "unrelated.txt"]);
        fs::write(app.join("pubspec.yaml"), version("1.1.0+2")).unwrap();

        let snapshot = crate::projects::inspect_project(&app).unwrap();
        let preview = preview_commit(&env, &app, &snapshot).unwrap();
        assert_eq!(preview.files, ["pubspec.yaml"]);
        assert!(ReleaseCommit::new(&env, &app, preview, "expired", "v1.1.0+2".into()).is_err());
        let preview = preview_commit(&env, &app, &snapshot).unwrap();
        let stamp = preview.stamp.clone();
        let release = ReleaseCommit::new(&env, &app, preview, &stamp, "v1.1.0+2".into()).unwrap();
        run_step(release.commit_step().unwrap());
        run_step(release.tag_step(&env).unwrap());
        assert_eq!(
            repo_git(&["diff", "--cached", "--name-only"]).trim(),
            "unrelated.txt"
        );
        assert_eq!(
            repo_git(&["show", "--format=%s", "--name-only", "v1.1.0+2"])
                .lines()
                .last(),
            Some("my app/pubspec.yaml")
        );
        let preview = preview_commit(&env, &app, &snapshot).unwrap();
        let stamp = preview.stamp.clone();
        assert!(ReleaseCommit::new(&env, &app, preview, &stamp, "v1.1.0+2".into()).is_err());
    }
}
