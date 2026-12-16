use crate::projects::{Platform, ProjectKind, ProjectSnapshot};
use crate::tools::{arguments, Check, ToolEnvironment};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub platform: Option<Platform>,
    pub enabled: bool,
    pub reason: Option<String>,
    pub schemes: Vec<String>,
    pub default_scheme: Option<String>,
    pub modules: Vec<String>,
    pub default_module: Option<String>,
    pub command_hint: Option<String>,
    pub supports_pod_install: bool,
    pub requires_simulator: bool,
}

impl Target {
    fn new(
        id: &'static str,
        label: &'static str,
        description: &'static str,
        platform: Option<Platform>,
        reason: Option<&str>,
    ) -> Self {
        Self {
            id,
            label,
            description,
            platform,
            enabled: reason.is_none(),
            reason: reason.map(str::to_owned),
            schemes: Vec::new(),
            default_scheme: None,
            modules: Vec::new(),
            default_module: None,
            command_hint: None,
            supports_pod_install: false,
            requires_simulator: false,
        }
    }

    fn with_hint(mut self, command: &str) -> Self {
        self.command_hint = Some(command.into());
        self
    }

    fn with_modules(mut self, snapshot: &ProjectSnapshot) -> Self {
        self.modules.clone_from(&snapshot.android_modules);
        self.default_module = self
            .modules
            .iter()
            .find(|module| *module == ":app")
            .or_else(|| self.modules.first())
            .cloned();
        self
    }

    fn with_schemes(mut self, snapshot: &ProjectSnapshot, mut schemes: Vec<String>) -> Self {
        schemes.sort_unstable();
        schemes.dedup();
        self.default_scheme = schemes
            .iter()
            .find(|scheme| **scheme == snapshot.name)
            .or_else(|| schemes.first())
            .cloned();
        self.schemes = schemes;
        self
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BuildOptions {
    pub scheme: Option<String>,
    pub module: Option<String>,
    pub variant: Option<String>,
    pub clean: bool,
    pub pub_get: Option<bool>,
    pub pod_install: bool,
    pub export_options_path: Option<String>,
    pub simulator: Option<String>,
}

pub struct Step {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub directory: PathBuf,
}

impl Step {
    fn new(program: PathBuf, directory: &Path, args: &[&str]) -> Self {
        Self {
            program,
            directory: directory.to_owned(),
            args: arguments(args),
        }
    }
}

struct BuildTools {
    flutter: Option<PathBuf>,
    java: Option<PathBuf>,
    sdk: Option<PathBuf>,
    xcode: Option<PathBuf>,
    node: Option<PathBuf>,
    npm: Option<PathBuf>,
    gradle: Option<PathBuf>,
    android_root: Option<PathBuf>,
    pod: Option<PathBuf>,
    git: Option<PathBuf>,
}

impl BuildTools {
    fn resolve(env: &ToolEnvironment, root: &Path, snapshot: &ProjectSnapshot) -> Self {
        let android_root = snapshot.android_path.as_deref().map(|path| root.join(path));
        let gradle = android_root.as_deref().and_then(|directory| {
            let script = directory.join(if cfg!(windows) {
                "gradlew.bat"
            } else {
                "gradlew"
            });
            script
                .is_file()
                .then_some(script)
                .or_else(|| env.find("gradle"))
        });
        Self {
            flutter: (snapshot.kind == ProjectKind::Flutter)
                .then(|| env.flutter(root))
                .flatten(),
            java: android_root.as_ref().and_then(|_| env.java()),
            sdk: android_root.as_ref().and_then(|_| env.android_sdk()),
            xcode: snapshot
                .platforms
                .contains(&Platform::Ios)
                .then(|| env.xcode())
                .flatten(),
            node: (snapshot.kind == ProjectKind::ReactNative)
                .then(|| env.find("node"))
                .flatten(),
            npm: (snapshot.kind == ProjectKind::ReactNative)
                .then(|| env.find("npm"))
                .flatten(),
            gradle,
            android_root,
            pod: (cfg!(target_os = "macos") && snapshot.platforms.contains(&Platform::Ios))
                .then(|| env.find("pod"))
                .flatten(),
            git: env.find("git"),
        }
    }

    fn targets(&self, root: &Path, snapshot: &ProjectSnapshot) -> Vec<Target> {
        let flutter = snapshot.kind == ProjectKind::Flutter;
        let react_native = snapshot.kind == ProjectKind::ReactNative;
        let flutter_error = self
            .flutter
            .is_none()
            .then_some("Flutter SDK bulunamadı. SDK’nın bin klasörünü PATH’e ekleyin.");
        let pod_available = pod_directory(root, snapshot, None).is_some();
        let mut targets = Vec::new();

        if snapshot.platforms.contains(&Platform::Android) {
            let reason = if snapshot.expo_managed && self.android_root.is_none() {
                Some("Bu Expo projesinde yerel Android klasörü bulunamadı.")
            } else if flutter {
                flutter_error
            } else if self.gradle.is_none() {
                Some("Gradle Wrapper veya sistemde Gradle bulunamadı.")
            } else if self.java.is_none() {
                Some("Java bulunamadı. JDK kurun veya JAVA_HOME değerini ayarlayın.")
            } else if snapshot.android_modules.is_empty() {
                Some("Bir Android uygulama modülü bulunamadı.")
            } else {
                None
            };
            for (id, label, description, flutter_cmd, gradle_cmd) in [
                (
                    "android-aab",
                    "Android App Bundle",
                    "Google Play için release AAB paketi",
                    "flutter build appbundle --release",
                    "gradlew :app:bundleRelease",
                ),
                (
                    "android-apk",
                    "Android APK",
                    "Cihazda test etmek için release APK paketi",
                    "flutter build apk --release",
                    "gradlew :app:assembleRelease",
                ),
            ] {
                let mut target =
                    Target::new(id, label, description, Some(Platform::Android), reason)
                        .with_hint(if flutter { flutter_cmd } else { gradle_cmd });
                if !flutter {
                    target = target.with_modules(snapshot);
                }
                targets.push(target);
            }
        }

        let schemes = snapshot
            .xcode_projects
            .iter()
            .flat_map(|project| project.schemes.iter().cloned())
            .collect::<Vec<_>>();
        if snapshot.platforms.contains(&Platform::Ios) {
            let reason = if !cfg!(target_os = "macos") {
                Some("iOS arşivi ve IPA için macOS ve Xcode gerekir.")
            } else if self.xcode.is_none() {
                Some("Tam Xcode kurulumu bulunamadı. Xcode’u açıp komut satırı araçlarını seçin.")
            } else if snapshot.expo_managed && snapshot.xcode_projects.is_empty() {
                Some("Bu Expo projesinde yerel iOS klasörü bulunamadı.")
            } else if flutter {
                flutter_error
            } else if snapshot.xcode_projects.is_empty() {
                Some("Xcode proje veya çalışma alanı bulunamadı.")
            } else {
                None
            };
            let mut target = if flutter {
                Target::new(
                    "ios-ipa",
                    "iOS IPA",
                    "Flutter ile release IPA ve Xcode arşivi",
                    Some(Platform::Ios),
                    reason,
                )
                .with_hint("flutter build ipa --release")
            } else {
                Target::new(
                    "ios-archive",
                    "iOS Archive",
                    "Xcode arşivi ve isteğe bağlı IPA dışa aktarma",
                    Some(Platform::Ios),
                    reason,
                )
                .with_schemes(snapshot, schemes.clone())
                .with_hint("xcodebuild archive")
            };
            target.supports_pod_install = pod_available;
            targets.push(target);
        }

        let android = targets
            .iter()
            .find(|target| target.id == "android-aab")
            .cloned();
        let ios = targets
            .iter()
            .find(|target| matches!(target.id, "ios-ipa" | "ios-archive"))
            .cloned();
        if let (Some(android), Some(ios)) = (&android, &ios) {
            if flutter || react_native {
                let reason = android.reason.as_deref().or(ios.reason.as_deref());
                let mut both = Target::new(
                    "both-release",
                    "Android + iOS",
                    "Önce release AAB, ardından iOS sürümünü oluştur",
                    None,
                    reason,
                )
                .with_hint(if flutter {
                    "flutter build appbundle → flutter build ipa"
                } else {
                    "gradlew bundleRelease → xcodebuild archive"
                });
                both.supports_pod_install = ios.supports_pod_install;
                both.schemes.clone_from(&ios.schemes);
                both.default_scheme.clone_from(&ios.default_scheme);
                both.modules.clone_from(&android.modules);
                both.default_module.clone_from(&android.default_module);
                targets.push(both);
            }
        }

        if flutter {
            for (id, label, description, hint) in [
                (
                    "analyze",
                    "Flutter Analyze",
                    "Statik Dart analizini çalıştır",
                    "flutter analyze",
                ),
                (
                    "test",
                    "Flutter Test",
                    "Projenin Flutter testlerini çalıştır",
                    "flutter test",
                ),
                (
                    "dependencies",
                    "Flutter Pub Get",
                    "Flutter bağımlılıklarını çözümle",
                    "flutter pub get",
                ),
                (
                    "clean",
                    "Flutter Clean",
                    "Derleme önbelleğini temizle ve bağımlılıkları yenile",
                    "flutter clean → flutter pub get",
                ),
            ] {
                targets
                    .push(Target::new(id, label, description, None, flutter_error).with_hint(hint));
            }
        } else if let Some(android) = &android {
            for (id, label, description, hint) in [
                (
                    if react_native { "android-test" } else { "test" },
                    "Android birim testleri",
                    "Seçilen Gradle varyantının birim testlerini çalıştır",
                    "gradlew :app:testReleaseUnitTest",
                ),
                (
                    if react_native { "android-lint" } else { "lint" },
                    "Android Lint",
                    "Seçilen Gradle varyantında statik analiz çalıştır",
                    "gradlew :app:lintRelease",
                ),
            ] {
                targets.push(
                    Target::new(
                        id,
                        label,
                        description,
                        Some(Platform::Android),
                        android.reason.as_deref(),
                    )
                    .with_modules(snapshot)
                    .with_hint(hint),
                );
            }
        }

        if react_native {
            let package = fs::read(root.join("package.json"))
                .ok()
                .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok());
            for (id, label) in [("lint", "React Native Lint"), ("test", "React Native Test")] {
                let script_defined = package
                    .as_ref()
                    .and_then(|json| json["scripts"][id].as_str())
                    .is_some_and(|script| !script.trim().is_empty());
                if script_defined {
                    let reason = (self.node.is_none() || self.npm.is_none())
                        .then_some("Bu komut için Node.js ve npm gerekir.");
                    targets.push(
                        Target::new(
                            id,
                            label,
                            "package.json içindeki komutu çalıştır",
                            None,
                            reason,
                        )
                        .with_hint(&format!("npm run {id}")),
                    );
                }
            }
        }

        if !flutter {
            if let Some(ios) = &ios {
                if !schemes.is_empty() {
                    targets.push(
                        Target::new(
                            "ios-analyze",
                            "Xcode Analyze",
                            "Statik Xcode analizini çalıştır",
                            Some(Platform::Ios),
                            ios.reason.as_deref(),
                        )
                        .with_schemes(snapshot, schemes.clone())
                        .with_hint("xcodebuild analyze"),
                    );
                }
                let test_schemes = schemes
                    .into_iter()
                    .filter(|scheme| {
                        snapshot.xcode_projects.iter().any(|project| {
                            project.schemes.contains(scheme)
                                && shared_scheme_has_tests(root, &project.path, scheme)
                        })
                    })
                    .collect::<Vec<_>>();
                if !test_schemes.is_empty() {
                    let mut test = Target::new(
                        "ios-test",
                        "Xcode Test",
                        "Paylaşılan scheme testlerini seçilen simülatörde çalıştır",
                        Some(Platform::Ios),
                        ios.reason.as_deref(),
                    )
                    .with_schemes(snapshot, test_schemes)
                    .with_hint("xcodebuild test");
                    test.requires_simulator = true;
                    targets.push(test);
                }
            }
        }

        if pod_available {
            let reason = if !cfg!(target_os = "macos") {
                Some("CocoaPods kurulumu için macOS gerekir.")
            } else if self.pod.is_none() {
                Some("CocoaPods komutu bulunamadı. CocoaPods’u PATH'e ekleyin.")
            } else {
                None
            };
            targets.push(
                Target::new(
                    "pod-install",
                    "CocoaPods Install",
                    "Podfile bağımlılıklarını kur",
                    None,
                    reason,
                )
                .with_hint("pod install"),
            );
        }

        let git_reason = if self.git.is_none() {
            Some("Git PATH üzerinde bulunamadı.")
        } else if !root.ancestors().any(|folder| folder.join(".git").exists()) {
            Some("Bir Git çalışma ağacı bulunamadı.")
        } else {
            None
        };
        targets.push(
            Target::new(
                "git-status",
                "Git Durumu",
                "Çalışma ağacını ve yerel dalları göster",
                None,
                git_reason,
            )
            .with_hint("git status --short --branch → git branch --list"),
        );
        targets
    }

    fn checks(&self, env: &ToolEnvironment, snapshot: &ProjectSnapshot) -> Vec<Check> {
        let mut checks = vec![Check::tool(
            "Git",
            env.find("git").as_deref(),
            "Git PATH üzerinde bulunamadı.",
        )];
        if snapshot.kind == ProjectKind::Flutter {
            checks.push(Check::tool(
                "Flutter SDK",
                self.flutter.as_deref(),
                "Flutter PATH üzerinde bulunamadı.",
            ));
        }
        if snapshot.platforms.contains(&Platform::Android) && self.android_root.is_some() {
            let local = self
                .android_root
                .as_ref()
                .map(|root| root.join("local.properties"))
                .filter(|path| {
                    fs::read_to_string(path).is_ok_and(|content| {
                        content
                            .lines()
                            .any(|line| line.trim_start().starts_with("sdk.dir="))
                    })
                });
            checks.push(Check::tool(
                "Android SDK",
                self.sdk.as_deref().or(local.as_deref()),
                "Android SDK yolu algılanamadı.",
            ));
            checks.push(Check::tool(
                "Java",
                self.java.as_deref(),
                "PATH veya JAVA_HOME üzerinde bir JDK bulunamadı.",
            ));
            if snapshot.kind != ProjectKind::Flutter {
                checks.push(Check::tool(
                    "Gradle",
                    self.gradle.as_deref(),
                    "Gradle Wrapper veya Gradle bulunamadı.",
                ));
            }
        }
        if snapshot.platforms.contains(&Platform::Ios) {
            checks.push(Check::tool(
                "Xcode",
                self.xcode.as_deref(),
                "iOS build için macOS ve Xcode gerekir.",
            ));
        }
        if snapshot.kind == ProjectKind::ReactNative {
            checks.push(Check::tool(
                "Node.js",
                self.node.as_deref(),
                "Node.js PATH üzerinde bulunamadı.",
            ));
            checks.push(Check::tool(
                "npm",
                self.npm.as_deref(),
                "npm PATH üzerinde bulunamadı.",
            ));
        }
        checks
    }
}

pub fn describe(
    env: &ToolEnvironment,
    root: &Path,
    snapshot: &ProjectSnapshot,
) -> (Vec<Target>, Vec<Check>) {
    let tools = BuildTools::resolve(env, root, snapshot);
    (tools.targets(root, snapshot), tools.checks(env, snapshot))
}

pub fn plan(
    env: &ToolEnvironment,
    root: &Path,
    snapshot: &ProjectSnapshot,
    id: &str,
    options: BuildOptions,
    build_id: &str,
) -> Result<(Target, Vec<Step>), String> {
    let tools = BuildTools::resolve(env, root, snapshot);
    let target = tools
        .targets(root, snapshot)
        .into_iter()
        .find(|target| target.id == id)
        .ok_or("Bu işlem seçili projede kullanılamıyor.")?;
    if let Some(reason) = &target.reason {
        return Err(reason.clone());
    }
    let steps = plan_steps(&tools, root, snapshot, &target, &options, build_id)?;
    Ok((target, steps))
}

fn plan_steps(
    tools: &BuildTools,
    root: &Path,
    snapshot: &ProjectSnapshot,
    target: &Target,
    options: &BuildOptions,
    build_id: &str,
) -> Result<Vec<Step>, String> {
    let kind = snapshot.kind;
    let mut steps = Vec::new();
    match target.id {
        "git-status" => {
            let git = tools.git.as_ref().ok_or("Git bulunamadı.")?;
            let flags = [
                "--no-pager",
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
            ];
            for command in [
                &["status", "--short", "--branch"][..],
                &["branch", "--list"][..],
            ] {
                let mut step = Step::new(git.clone(), root, &flags);
                step.args.extend(arguments(command));
                steps.push(step);
            }
        }
        "pod-install" => {
            steps.push(pod_step(tools, root, snapshot, None)?);
        }
        _ if kind == ProjectKind::Flutter => {
            steps = flutter_steps(tools, root, snapshot, target, options)?;
        }
        "test" | "lint" if kind == ProjectKind::ReactNative => {
            let npm = tools.npm.as_ref().ok_or("npm bulunamadı.")?;
            steps.push(Step::new(npm.clone(), root, &["run", target.id]));
        }
        "android-aab" | "android-apk" | "android-test" | "android-lint" | "test" | "lint" => {
            steps = gradle_steps(tools, target, options, target.id)?;
        }
        "ios-archive" | "both-release" => {
            if target.id == "both-release" {
                steps = gradle_steps(tools, target, options, "android-aab")?;
            }
            steps.extend(xcode_steps(
                tools, root, snapshot, target, options, build_id,
            )?);
        }
        "ios-analyze" | "ios-test" => {
            steps = xcode_steps(tools, root, snapshot, target, options, build_id)?;
        }
        _ => return Err("Derleme komutu bulunamadı.".into()),
    }
    Ok(steps)
}

fn flutter_steps(
    tools: &BuildTools,
    root: &Path,
    snapshot: &ProjectSnapshot,
    target: &Target,
    options: &BuildOptions,
) -> Result<Vec<Step>, String> {
    let flutter = tools.flutter.as_ref().ok_or("Flutter SDK bulunamadı.")?;
    let step = |args: &[&str]| Step::new(flutter.clone(), root, args);
    let id = target.id;
    match id {
        "analyze" => return Ok(vec![step(&["analyze"])]),
        "test" => return Ok(vec![step(&["test"])]),
        "dependencies" => return Ok(vec![step(&["pub", "get"])]),
        "clean" => return Ok(vec![step(&["clean"]), step(&["pub", "get"])]),
        "android-aab" | "android-apk" | "ios-ipa" | "both-release" => {}
        _ => return Err("Flutter işlemi bulunamadı.".into()),
    };

    let mut steps = Vec::new();
    if options.clean {
        steps.push(step(&["clean"]));
    }
    if options.clean || options.pub_get.unwrap_or(true) {
        steps.push(step(&["pub", "get"]));
    }
    if matches!(id, "android-aab" | "both-release") {
        steps.push(step(&["build", "appbundle", "--release", "--no-pub"]));
    } else if id == "android-apk" {
        steps.push(step(&["build", "apk", "--release", "--no-pub"]));
    }
    if matches!(id, "ios-ipa" | "both-release") {
        if options.pod_install && target.supports_pod_install {
            steps.push(pod_step(tools, root, snapshot, None)?);
        }
        let mut ipa = step(&["build", "ipa", "--release", "--no-pub"]);
        if let Some(path) = export_options_path(options.export_options_path.as_deref())? {
            ipa.args.push("--export-options-plist".into());
            ipa.args.push(path.into_os_string());
        }
        steps.push(ipa);
    }
    Ok(steps)
}

fn gradle_steps(
    tools: &BuildTools,
    target: &Target,
    options: &BuildOptions,
    id: &str,
) -> Result<Vec<Step>, String> {
    let directory = tools
        .android_root
        .as_deref()
        .ok_or("Android klasörü bulunamadı.")?;
    let gradle = tools.gradle.as_ref().ok_or("Gradle bulunamadı.")?;
    let module = options
        .module
        .as_deref()
        .or(target.default_module.as_deref())
        .filter(|module| {
            target
                .modules
                .iter()
                .any(|configured| configured == *module)
        })
        .ok_or("Geçerli bir Android uygulama modülü seçin.")?;
    let release = matches!(id, "android-aab" | "android-apk");
    let variant = android_variant(options.variant.as_deref(), release)?;
    let suffix = match id {
        "android-aab" => format!("bundle{variant}"),
        "android-apk" => format!("assemble{variant}"),
        "android-test" | "test" => format!("test{variant}UnitTest"),
        "android-lint" | "lint" => format!("lint{variant}"),
        _ => return Err("Gradle işlemi bulunamadı.".into()),
    };
    let prefix = module.trim_end_matches(':');
    let step = |task: &str| {
        if cfg!(unix) && gradle.file_name().is_some_and(|name| name == "gradlew") {
            let mut step = Step::new(PathBuf::from("/bin/sh"), directory, &[]);
            step.args.push(gradle.clone().into_os_string());
            step.args
                .extend(arguments(&["--no-daemon", "--console=plain", task]));
            step
        } else {
            Step::new(
                gradle.clone(),
                directory,
                &["--no-daemon", "--console=plain", task],
            )
        }
    };
    let mut steps = Vec::new();
    if options.clean {
        steps.push(step(&format!("{prefix}:clean")));
    }
    steps.push(step(&format!("{prefix}:{suffix}")));
    Ok(steps)
}

fn xcode_steps(
    tools: &BuildTools,
    root: &Path,
    snapshot: &ProjectSnapshot,
    target: &Target,
    options: &BuildOptions,
    build_id: &str,
) -> Result<Vec<Step>, String> {
    let xcode = tools.xcode.as_ref().ok_or("Xcode bulunamadı.")?;
    let scheme = options
        .scheme
        .as_deref()
        .map(str::trim)
        .filter(|scheme| !scheme.is_empty())
        .or(target.default_scheme.as_deref())
        .filter(|scheme| {
            !scheme.starts_with('-') && scheme.len() <= 160 && !scheme.chars().any(char::is_control)
        })
        .ok_or("Bir Xcode scheme seçin veya adını yazın.")?;
    if target.requires_simulator && !target.schemes.iter().any(|configured| configured == scheme) {
        return Err("Test içeren bir paylaşılan Xcode scheme seçin.".into());
    }
    let project =
        select_xcode_project(root, snapshot, target, scheme).ok_or("Xcode projesi bulunamadı.")?;
    let project_path = dunce::canonicalize(root.join(&project.path))
        .ok()
        .filter(|path| path.starts_with(root))
        .ok_or("Xcode proje yolu geçersiz.")?;
    let make_step = |args: Vec<OsString>| Step {
        program: xcode.clone(),
        directory: root.to_owned(),
        args,
    };

    let mut steps = Vec::new();
    let archiving = matches!(target.id, "both-release" | "ios-archive");
    let container = if archiving && options.pod_install && target.supports_pod_install {
        steps.push(pod_step(tools, root, snapshot, Some(&project.path))?);
        project_path.with_extension("xcworkspace")
    } else {
        project_path
    };
    let mut base = arguments(&[if is_workspace(&container) {
        "-workspace"
    } else {
        "-project"
    }]);
    base.push(container.into_os_string());
    base.extend(arguments(&["-scheme", scheme, "-destination"]));

    if !archiving {
        let (action, destination) = if target.requires_simulator {
            ("test", simulator_destination(options.simulator.as_deref())?)
        } else {
            ("analyze", "generic/platform=iOS Simulator".into())
        };
        base.push(destination.into());
        base.push(action.into());
        steps.push(make_step(base));
        return Ok(steps);
    }

    let export = export_options_path(options.export_options_path.as_deref())?;
    let output = archive_directory(root, build_id)?;
    let archive = output.join("Release.xcarchive");
    base.push("generic/platform=iOS".into());
    if options.clean {
        let mut clean = base.clone();
        clean.push("clean".into());
        steps.push(make_step(clean));
    }
    base.push("-archivePath".into());
    base.push(archive.clone().into_os_string());
    base.push("archive".into());
    steps.push(make_step(base));
    if let Some(plist) = export {
        steps.push(make_step(vec![
            "-exportArchive".into(),
            "-archivePath".into(),
            archive.into_os_string(),
            "-exportOptionsPlist".into(),
            plist.into_os_string(),
            "-exportPath".into(),
            output.join("ipa").into_os_string(),
        ]));
    }
    Ok(steps)
}

fn is_workspace(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "xcworkspace")
}

fn select_xcode_project<'a>(
    root: &Path,
    snapshot: &'a ProjectSnapshot,
    target: &Target,
    scheme: &str,
) -> Option<&'a crate::projects::XcodeProject> {
    let candidates = &snapshot.xcode_projects;
    let includes_scheme = |candidate: &&crate::projects::XcodeProject| {
        candidate.schemes.iter().any(|name| name == scheme)
    };
    let workspace =
        |candidate: &&crate::projects::XcodeProject| is_workspace(Path::new(&candidate.path));
    let has_test = |candidate: &&crate::projects::XcodeProject| {
        shared_scheme_has_tests(root, &candidate.path, scheme)
    };
    let matching = candidates.iter().filter(includes_scheme).find(|candidate| {
        workspace(candidate) && (!target.requires_simulator || has_test(candidate))
    });
    let project = candidates
        .iter()
        .filter(includes_scheme)
        .find(|candidate| !target.requires_simulator || has_test(candidate));
    let same_name = project.and_then(|project| {
        candidates.iter().find(|candidate| {
            workspace(candidate)
                && Path::new(&candidate.path).with_extension("xcodeproj")
                    == Path::new(&project.path)
        })
    });
    matching
        .or(same_name)
        .or(project)
        .or_else(|| candidates.iter().find(workspace))
        .or_else(|| candidates.first())
}

fn pod_directory(
    root: &Path,
    snapshot: &ProjectSnapshot,
    project: Option<&str>,
) -> Option<PathBuf> {
    let project_directory = |path: &str| Path::new(path).parent().map(|folder| root.join(folder));
    let has_podfile = |path: PathBuf| {
        let directory = dunce::canonicalize(path).ok()?;
        let podfile = dunce::canonicalize(directory.join("Podfile")).ok()?;
        (directory.starts_with(root) && podfile.is_file() && podfile.starts_with(root))
            .then_some(directory)
    };
    if let Some(project) = project {
        return project_directory(project).and_then(has_podfile);
    }
    [root.join("ios"), root.to_owned()]
        .into_iter()
        .chain(
            snapshot
                .xcode_projects
                .iter()
                .filter_map(|project| project_directory(&project.path)),
        )
        .find_map(has_podfile)
}

fn pod_step(
    tools: &BuildTools,
    root: &Path,
    snapshot: &ProjectSnapshot,
    project: Option<&str>,
) -> Result<Step, String> {
    let pod = tools
        .pod
        .as_ref()
        .ok_or("CocoaPods bulunamadı. pod komutunu PATH’e ekleyin.")?;
    let directory = pod_directory(root, snapshot, project)
        .ok_or("Seçilen iOS projesinde Podfile bulunamadı.")?;
    Ok(Step::new(pod.clone(), &directory, &["install"]))
}

fn shared_scheme_has_tests(root: &Path, container: &str, scheme: &str) -> bool {
    if scheme.contains(['/', '\\']) {
        return false;
    }
    let path = root
        .join(container)
        .join("xcshareddata/xcschemes")
        .join(format!("{scheme}.xcscheme"));
    let Ok(path) = dunce::canonicalize(path) else {
        return false;
    };
    if !path.starts_with(root)
        || !fs::metadata(&path).is_ok_and(|metadata| metadata.len() <= 1024 * 1024)
    {
        return false;
    }
    let Ok(contents) = fs::read_to_string(path) else {
        return false;
    };
    static ACTION: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?s)<TestAction\b[^>]*>(.*?)</TestAction>").expect("valid scheme expression")
    });
    static TESTABLE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?s)<TestableReference\b[^>]*>").expect("valid test reference expression")
    });
    static SKIPPED: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"skipped\s*=\s*"YES""#).expect("valid skipped expression")
    });
    static PLAN: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"<TestPlanReference\b").expect("valid test plan expression")
    });
    let Some(test_action) = ACTION
        .captures(&contents)
        .and_then(|matches| matches.get(1))
    else {
        return false;
    };
    let action = test_action.as_str();
    PLAN.is_match(action)
        || TESTABLE
            .find_iter(action)
            .any(|reference| !SKIPPED.is_match(reference.as_str()))
}

fn simulator_destination(value: Option<&str>) -> Result<String, String> {
    let value = value
        .map(str::trim)
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 120
                && !value.contains([',', '='])
                && !value.chars().any(char::is_control)
        })
        .ok_or("Xcode Test için kurulu bir iOS simülatörünün adını veya UDID’sini girin.")?;
    let key = if uuid::Uuid::parse_str(value).is_ok() {
        "id"
    } else {
        "name"
    };
    Ok(format!("platform=iOS Simulator,{key}={value}"))
}

fn android_variant(value: Option<&str>, release: bool) -> Result<String, String> {
    let value = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("release");
    if value.len() > 80
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err("Geçerli bir Android release varyantı girin. Örnek productionRelease".into());
    }
    let mut variant = value.to_owned();
    variant[..1].make_ascii_uppercase();
    if release && !variant.ends_with("Release") {
        return Err("Android varyantı Release ile bitmelidir. Örnek productionRelease".into());
    }
    Ok(variant)
}

fn export_options_path(value: Option<&str>) -> Result<Option<PathBuf>, String> {
    let Some(value) = value.filter(|path| !path.trim().is_empty()) else {
        return Ok(None);
    };
    let path = PathBuf::from(value);
    let valid = path.is_absolute()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("plist"))
        && path.is_file()
        && fs::metadata(&path).is_ok_and(|metadata| metadata.len() <= 1024 * 1024)
        && plist::Value::from_file(&path).is_ok_and(|value| value.as_dictionary().is_some());
    if !valid {
        return Err("Geçerli bir ExportOptions.plist dosyası seçin.".into());
    }
    Ok(Some(path))
}

fn archive_directory(root: &Path, build_id: &str) -> Result<PathBuf, String> {
    let mut path = root.to_owned();
    for part in ["build", "release-manager", "ios", build_id] {
        path.push(part);
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("iOS çıktı klasörü oluşturulamadı: {error}")),
        }
        if !dunce::canonicalize(&path)
            .is_ok_and(|resolved| resolved.starts_with(root) && resolved.is_dir())
        {
            return Err("iOS çıktı klasörü proje içinde olmalıdır.".into());
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flutter_combined_release_prepares_once_and_installs_pods_before_ios() {
        let project = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(project.path()).unwrap();
        fs::write(root.join("pubspec.yaml"), "name: release_example\nversion: 1.2.0+3\ndependencies:\n  flutter:\n    sdk: flutter\n").unwrap();
        fs::create_dir(root.join("ios")).unwrap();
        fs::create_dir(root.join("android")).unwrap();
        fs::write(root.join("ios/Podfile"), "").unwrap();
        let snapshot = crate::projects::inspect_project(&root).unwrap();
        let tools = BuildTools {
            flutter: Some("flutter".into()),
            pod: Some("pod".into()),
            java: None,
            sdk: None,
            xcode: None,
            node: None,
            npm: None,
            gradle: None,
            android_root: None,
            git: None,
        };
        let mut target = Target::new("both-release", "Android + iOS", "", None, None);
        target.supports_pod_install = true;
        let options = BuildOptions {
            clean: true,
            pub_get: Some(false),
            pod_install: true,
            ..Default::default()
        };
        let steps = flutter_steps(&tools, &root, &snapshot, &target, &options).unwrap();
        let rendered = steps
            .iter()
            .map(|step| {
                std::iter::once(step.program.as_os_str())
                    .chain(step.args.iter().map(OsString::as_os_str))
                    .map(|value| value.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>();
        assert_eq!(
            rendered,
            [
                "flutter clean",
                "flutter pub get",
                "flutter build appbundle --release --no-pub",
                "pod install",
                "flutter build ipa --release --no-pub",
            ]
        );
        assert_eq!(steps[3].directory, root.join("ios"));
    }
}
