use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use tempfile::NamedTempFile;
use walkdir::{DirEntry, WalkDir};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectKind {
    Flutter,
    Ios,
    Android,
    ReactNative,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Platform {
    Ios,
    Android,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSnapshot {
    pub kind: ProjectKind,
    pub name: String,
    pub path: String,
    pub platforms: Vec<Platform>,
    pub version_sources: Vec<VersionSource>,
    pub artifacts: Vec<Artifact>,
    pub warnings: Vec<String>,
    pub xcode_projects: Vec<XcodeProject>,
    pub android_path: Option<String>,
    pub android_modules: Vec<String>,
    pub application_ids: Vec<ApplicationId>,
    pub expo_managed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSource {
    pub path: String,
    pub label: String,
    pub version: Option<String>,
    pub build_number: Option<String>,
    pub editable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub path: String,
    pub label: String,
    pub platform: Platform,
    pub modified_at: u64,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct XcodeProject {
    pub path: String,
    pub schemes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplicationId {
    pub platform: Platform,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionPreview {
    pub version: String,
    pub build_number: String,
    pub changes: Vec<VersionChange>,
    #[serde(skip)]
    edits: Vec<Edit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VersionChange {
    pub path: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Edit {
    path: PathBuf,
    before: String,
    after: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldKind {
    Version,
    Build,
    Combined,
}

struct Field {
    kind: FieldKind,
    value: String,
    range: Option<Range<usize>>,
}

struct Document {
    path: PathBuf,
    label: &'static str,
    text: String,
    fields: Vec<Field>,
}

impl Document {
    fn summary(&self, root: &Path) -> VersionSource {
        let mut versions = BTreeSet::new();
        let mut numbers = BTreeSet::new();
        for field in &self.fields {
            match field.kind {
                FieldKind::Version => {
                    versions.insert(field.value.as_str());
                }
                FieldKind::Build => {
                    numbers.insert(field.value.as_str());
                }
                FieldKind::Combined => {
                    let (version, number) =
                        field.value.split_once('+').unwrap_or((&field.value, ""));
                    versions.insert(version);
                    if !number.is_empty() {
                        numbers.insert(number);
                    }
                }
            }
        }
        VersionSource {
            path: relative_display(root, &self.path),
            label: self.label.into(),
            version: joined_values(versions),
            build_number: joined_values(numbers),
            editable: self.fields.iter().any(|field| field.range.is_some()),
        }
    }
}

impl VersionSource {
    fn value(&self) -> String {
        match (&self.version, &self.build_number) {
            (Some(version), Some(build)) => format!("{version} ({build})"),
            (Some(version), None) => version.clone(),
            (None, Some(build)) => build.clone(),
            _ => "—".into(),
        }
    }
}

struct Inspection {
    root: PathBuf,
    snapshot: ProjectSnapshot,
    documents: Vec<Document>,
    android_outputs: Vec<PathBuf>,
}

pub fn inspect_project(path: &Path) -> Result<ProjectSnapshot, String> {
    let mut inspection = collect(path)?;
    inspection.snapshot.artifacts = find_artifacts(&inspection);
    Ok(inspection.snapshot)
}

pub fn preview_version(
    path: &Path,
    version: &str,
    build_number: &str,
) -> Result<VersionPreview, String> {
    let inspection = collect(path)?;
    let editable_build = inspection.documents.iter().any(|document| {
        document
            .fields
            .iter()
            .any(|field| field.range.is_some() && field.kind != FieldKind::Version)
    });
    validate_version(&inspection.snapshot, version, build_number, editable_build)?;

    let mut preview = VersionPreview {
        version: version.into(),
        build_number: build_number.into(),
        changes: Vec::new(),
        edits: Vec::new(),
    };
    for document in inspection.documents {
        let mut replacements = document
            .fields
            .iter()
            .filter_map(|field| field.range.clone().map(|range| (range, field.kind)))
            .collect::<Vec<_>>();
        if replacements.is_empty() {
            continue;
        }
        replacements.sort_unstable_by_key(|(range, _)| std::cmp::Reverse(range.start));
        let combined = format!("{version}+{build_number}");
        let mut after = document.text.clone();
        for (range, kind) in replacements {
            let value = match kind {
                FieldKind::Version => version,
                FieldKind::Build => build_number,
                FieldKind::Combined => &combined,
            };
            after.replace_range(range, value);
        }
        if after == document.text {
            continue;
        }

        let before = document.summary(&inspection.root);
        let mut changed_document = document;
        let previous = std::mem::replace(&mut changed_document.text, after);
        for field in &mut changed_document.fields {
            if field.range.is_some() {
                field.value = match field.kind {
                    FieldKind::Version => version.into(),
                    FieldKind::Build => build_number.into(),
                    FieldKind::Combined => combined.clone(),
                };
            }
        }
        let changed = changed_document.summary(&inspection.root);
        preview.changes.push(VersionChange {
            path: before.path.clone(),
            before: before.value(),
            after: changed.value(),
        });
        preview.edits.push(Edit {
            path: changed_document.path,
            before: previous,
            after: changed_document.text,
        });
    }
    if preview.edits.is_empty() {
        return Err("Değiştirilecek sürüm değeri bulunamadı. Proje zaten bu sürümde olabilir veya değerleri dinamik olarak üretiyor olabilir.".into());
    }
    Ok(preview)
}

pub fn apply_version(path: &Path, preview: &VersionPreview) -> Result<ProjectSnapshot, String> {
    let fresh = preview_version(path, &preview.version, &preview.build_number)
        .map_err(|message| format!("Sürüm önizlemesi artık geçerli değil. {message}"))?;
    if &fresh != preview {
        return Err("Önizlemeden sonra proje dosyaları değişti. Yeniden önizleyin.".into());
    }
    let root = canonical_root(path)?;
    let mut pending = Vec::new();
    for edit in &fresh.edits {
        let current = verified_edit_text(&root, edit, &edit.before)?;
        let permissions = fs::metadata(&edit.path)
            .map_err(|err| file_error(&root, &edit.path, err))?
            .permissions();
        let stage = stage_file(&edit.path, &edit.after, permissions.clone())
            .map_err(|err| file_error(&root, &edit.path, err))?;
        let backup = stage_file(&edit.path, &current, permissions)
            .map_err(|err| file_error(&root, &edit.path, err))?;
        pending.push((edit, stage, backup));
    }

    let mut committed = Vec::new();
    for (edit, stage, backup) in pending {
        let result = verified_edit_text(&root, edit, &edit.before).and_then(|_| {
            stage
                .persist(&edit.path)
                .map(|_| ())
                .map_err(|err| file_error(&root, &edit.path, err.error))
        });
        if let Err(err) = result {
            let mut rollback_errors = Vec::new();
            for (completed, backup) in committed.into_iter().rev() {
                if let Err(rollback_error) = restore_edit(&root, completed, backup) {
                    rollback_errors.push(rollback_error);
                }
            }
            return if rollback_errors.is_empty() {
                Err(err)
            } else {
                Err(format!(
                    "{err} Geri alınamayan dosyalar: {}",
                    rollback_errors.join(", ")
                ))
            };
        }
        committed.push((edit, backup));
    }
    inspect_project(&root)
}

fn restore_edit(root: &Path, edit: &Edit, backup: NamedTempFile) -> Result<(), String> {
    verified_edit_text(root, edit, &edit.after)?;
    backup
        .persist(&edit.path)
        .map(|_| ())
        .map_err(|err| file_error(root, &edit.path, err.error))
}

fn verified_edit_text(root: &Path, edit: &Edit, expected: &str) -> Result<String, String> {
    let current = read_inside(root, &edit.path);
    match current {
        Some(text) if text == expected => Ok(text),
        _ => Err(format!(
            "{} önizlemeden sonra değişti. Dosyayı kontrol edip yeniden önizleyin.",
            relative_display(root, &edit.path)
        )),
    }
}

fn stage_file(
    path: &Path,
    content: &str,
    permissions: fs::Permissions,
) -> Result<NamedTempFile, std::io::Error> {
    let mut temporary = NamedTempFile::new_in(path.parent().expect("project files have a parent"))?;
    temporary.write_all(content.as_bytes())?;
    temporary.as_file().set_permissions(permissions)?;
    temporary.as_file().sync_all()?;
    Ok(temporary)
}

fn collect(path: &Path) -> Result<Inspection, String> {
    let root = canonical_root(path)?;
    let pubspec_path = root.join("pubspec.yaml");
    let pubspec = read_inside(&root, &pubspec_path);
    let package_path = root.join("package.json");
    let package_text = read_inside(&root, &package_path);
    let package = package_text.as_deref().and_then(parse_json);
    let expo = package
        .as_ref()
        .is_some_and(|json| has_dependency(json, "expo"));
    let react_native = expo
        || package
            .as_ref()
            .is_some_and(|json| has_dependency(json, "react-native"));
    let flutter = pubspec.as_deref().is_some_and(|yaml| {
        rx(r"(?m)^[\t ]+sdk:[\t ]*['\x22]?flutter['\x22]?[\t ]*(?:#[^\r\n]*)?\r?$").is_match(yaml)
            || rx(r"(?m)^flutter:[\t ]*(?:#[^\r\n]*)?\r?$").is_match(yaml)
    });
    let xcode = discover_xcode(&root, flutter || react_native);
    let android = discover_android(&root, flutter || react_native);
    let kind = if flutter {
        ProjectKind::Flutter
    } else if react_native {
        ProjectKind::ReactNative
    } else if !xcode.projects.is_empty() {
        ProjectKind::Ios
    } else if android.is_some() {
        ProjectKind::Android
    } else {
        return Err("Bu klasörde Flutter, React Native, Xcode veya Android Gradle projesi bulunamadı. Uygulamanın proje kökünü seçin.".into());
    };

    let mut platforms = Vec::new();
    if !xcode.projects.is_empty() || (flutter && root.join("ios").is_dir()) {
        platforms.push(Platform::Ios);
    }
    if android.is_some() || (flutter && root.join("android").is_dir()) {
        platforms.push(Platform::Android);
    }
    let expo_managed = expo && xcode.projects.is_empty() && android.is_none();
    if expo_managed {
        platforms.extend([Platform::Ios, Platform::Android]);
    }

    let mut documents = Vec::new();
    let mut warnings = Vec::new();
    let expo_config_path = root.join("app.json");
    let expo_config = if expo_managed {
        read_inside(&root, &expo_config_path)
            .as_deref()
            .and_then(parse_json)
    } else {
        None
    };
    match kind {
        ProjectKind::Flutter => {
            collect_flutter(
                &root,
                pubspec_path.clone(),
                pubspec.as_deref().unwrap_or_default(),
                &mut documents,
                &mut warnings,
            );
        }
        ProjectKind::ReactNative => {
            if let Some(version) = package
                .as_ref()
                .and_then(|json| json.get("version"))
                .and_then(Value::as_str)
            {
                documents.push(read_only_document(
                    package_path,
                    "JavaScript paket sürümü",
                    Some(version),
                    None,
                ));
            }
            if expo_managed {
                let settings = expo_config
                    .as_ref()
                    .and_then(|json| json.get("expo").or(Some(json)));
                if let Some(settings) = settings {
                    let version = settings.get("version").and_then(Value::as_str);
                    let ios = settings.pointer("/ios/buildNumber").and_then(Value::as_str);
                    let android_code = settings
                        .pointer("/android/versionCode")
                        .and_then(Value::as_u64)
                        .map(|code| code.to_string());
                    if version.is_some() || ios.is_some() {
                        documents.push(read_only_document(
                            expo_config_path.clone(),
                            "Expo iOS sürümü",
                            version,
                            ios,
                        ));
                    }
                    if version.is_some() || android_code.is_some() {
                        documents.push(read_only_document(
                            expo_config_path.clone(),
                            "Expo Android sürümü",
                            version,
                            android_code.as_deref(),
                        ));
                    }
                }
                warnings.push("Expo projesi yerel iOS ve Android klasörleri içermiyor. Görülebilen sürümler statik app.json dosyasından alınır. EAS sürümü ve derlemeleri Expo üzerinden yönetilir.".into());
            }
        }
        _ => {}
    }

    let mut identifiers = Vec::new();
    if let Some(android) = &android {
        for module in &android.modules {
            add_identifiers(
                &mut identifiers,
                Platform::Android,
                android_identifiers(&module.text),
            );
            if kind != ProjectKind::Flutter {
                if let Some(document) = gradle_document(module.path.clone(), module.text.clone()) {
                    documents.push(document);
                }
            }
        }
    }
    for (path, text) in &xcode.project_files {
        add_identifiers(&mut identifiers, Platform::Ios, xcode_identifiers(text));
        if kind != ProjectKind::Flutter {
            collect_xcode(&root, path, text, &mut documents);
        }
    }
    if expo_managed {
        if let Some(settings) = expo_config
            .as_ref()
            .and_then(|json| json.get("expo").or(Some(json)))
        {
            for (platform, key) in [
                (Platform::Ios, "/ios/bundleIdentifier"),
                (Platform::Android, "/android/package"),
            ] {
                add_identifiers(
                    &mut identifiers,
                    platform,
                    settings
                        .pointer(key)
                        .and_then(Value::as_str)
                        .into_iter()
                        .map(str::to_owned),
                );
            }
        }
    }

    if platforms.is_empty() {
        warnings.push("Bu projede yerel bir mobil derleme hedefi bulunamadı.".into());
    }
    if !expo_managed
        && !documents
            .iter()
            .any(|document| document.fields.iter().any(|field| field.range.is_some()))
    {
        warnings.push("Düzenlenebilir bir sürüm kaynağı bulunamadı. Proje sürümü özel bir ayardan veya harici araçtan alıyor olabilir.".into());
    }
    if kind != ProjectKind::Flutter
        && documents.iter().any(|document| {
            !document.text.is_empty() && document.fields.iter().any(|field| field.range.is_none())
        })
    {
        warnings.push("Değişkenlerden alınan veya otomatik düzenlemeye uygun olmayan sürüm değerleri salt okunur gösterilir.".into());
    }

    let name = if flutter {
        pubspec
            .as_deref()
            .and_then(|source| yaml_literal(source, "name").map(|(value, _)| value))
    } else if react_native {
        expo_config
            .as_ref()
            .and_then(|json| json.pointer("/expo/name").or_else(|| json.get("name")))
            .or_else(|| package.as_ref().and_then(|json| json.get("name")))
            .and_then(Value::as_str)
            .map(str::to_owned)
    } else if kind == ProjectKind::Ios {
        xcode
            .project_files
            .first()
            .and_then(|(path, _)| path.parent()?.file_stem()?.to_str())
            .map(str::to_owned)
    } else {
        android.as_ref().and_then(|project| project.name.clone())
    }
    .filter(|name| !name.is_empty())
    .unwrap_or_else(|| {
        root.file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .into_owned()
    });

    let version_sources = documents
        .iter()
        .map(|document| document.summary(&root))
        .collect();
    let android_path = android
        .as_ref()
        .map(|project| relative_display(&root, &project.root));
    let android_modules = android
        .as_ref()
        .map(|project| {
            project
                .modules
                .iter()
                .map(|module| module.name.clone())
                .collect()
        })
        .unwrap_or_default();
    let android_outputs = android
        .as_ref()
        .map(|project| {
            project
                .modules
                .iter()
                .map(|module| {
                    module
                        .path
                        .parent()
                        .unwrap_or(&project.root)
                        .join("build/outputs")
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Inspection {
        snapshot: ProjectSnapshot {
            kind,
            name,
            path: display_path(&root),
            platforms,
            version_sources,
            artifacts: Vec::new(),
            warnings,
            xcode_projects: xcode.projects,
            android_path,
            android_modules,
            application_ids: identifiers,
            expo_managed,
        },
        root,
        documents,
        android_outputs,
    })
}

fn collect_flutter(
    root: &Path,
    path: PathBuf,
    pubspec: &str,
    documents: &mut Vec<Document>,
    warnings: &mut Vec<String>,
) {
    let mut canonical = None;
    if let Some((value, range)) = yaml_literal(pubspec, "version") {
        let editable =
            rx(r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?(?:\+[0-9]+)?$").is_match(&value);
        canonical = value
            .split_once('+')
            .map(|(version, number)| (version.to_owned(), number.to_owned()));
        documents.push(Document {
            path,
            label: "Flutter uygulama sürümü",
            text: pubspec.into(),
            fields: vec![Field {
                kind: FieldKind::Combined,
                value,
                range: editable.then_some(range),
            }],
        });
    } else {
        warnings.push("pubspec.yaml dosyasında tek satırlık bir version değeri bulunamadı.".into());
    }

    for (relative, label, name_key, number_key) in [
        (
            "android/local.properties",
            "Flutter tarafından üretilen Android sürümü",
            "flutter.versionName",
            "flutter.versionCode",
        ),
        (
            "ios/Flutter/Generated.xcconfig",
            "Flutter tarafından üretilen iOS sürümü",
            "FLUTTER_BUILD_NAME",
            "FLUTTER_BUILD_NUMBER",
        ),
    ] {
        let path = root.join(relative);
        let Some(text) = read_inside(root, &path) else {
            continue;
        };
        let version = property_value(&text, name_key);
        let build = property_value(&text, number_key);
        if version.is_some() || build.is_some() {
            if canonical
                .as_ref()
                .is_some_and(|(expected_version, expected_build)| {
                    version.as_ref() != Some(expected_version)
                        || build.as_ref() != Some(expected_build)
                })
            {
                warnings.push(format!("{relative} içindeki sürüm pubspec.yaml ile farklı. Flutter bu değerleri derleme sırasında yeniden üretir."));
            }
            documents.push(read_only_document(
                path,
                label,
                version.as_deref(),
                build.as_deref(),
            ));
        }
    }
}

fn yaml_literal(source: &str, key: &str) -> Option<(String, Range<usize>)> {
    let pattern = rx(&format!(
        r#"(?m)^\u{{feff}}?{}:[\t ]*(?P<value>"[^"\r\n]*"|'[^'\r\n]*'|[^\s#'"]+)[\t ]*(?:#[^\r\n]*)?\r?$"#,
        regex::escape(key)
    ));
    let mut matches = pattern.captures_iter(source);
    let value = matches.next()?.name("value")?;
    if matches.next().is_some() {
        return None;
    }
    let (value, range) = unquote(value.as_str(), value.start());
    Some((value.into(), range))
}

fn property_value(source: &str, key: &str) -> Option<String> {
    let pattern = rx(&format!(
        r"(?m)^[\t ]*{}[\t ]*=[\t ]*([^\r\n]*)",
        regex::escape(key)
    ));
    pattern
        .captures(source)
        .and_then(|captures| captures.get(1))
        .map(|value| value.as_str().trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn read_only_document(
    path: PathBuf,
    label: &'static str,
    version: Option<&str>,
    build: Option<&str>,
) -> Document {
    let fields = [(FieldKind::Version, version), (FieldKind::Build, build)]
        .into_iter()
        .filter_map(|(kind, value)| {
            Some(Field {
                kind,
                value: value?.into(),
                range: None,
            })
        })
        .collect();
    Document {
        path,
        label,
        text: String::new(),
        fields,
    }
}

fn validate_version(
    snapshot: &ProjectSnapshot,
    version: &str,
    build: &str,
    editable_build: bool,
) -> Result<(), String> {
    let apple = snapshot.platforms.contains(&Platform::Ios) || snapshot.kind == ProjectKind::Ios;
    let android =
        snapshot.platforms.contains(&Platform::Android) || snapshot.kind == ProjectKind::Android;
    if apple && !rx(r"^[0-9]{1,10}\.[0-9]{1,10}\.[0-9]{1,10}$").is_match(version) {
        return Err("iOS sürümü üç sayıdan oluşmalıdır. Örnek: 1.2.3.".into());
    }
    if !apple
        && snapshot.kind == ProjectKind::Flutter
        && !rx(r"^[0-9]{1,10}\.[0-9]{1,10}\.[0-9]{1,10}(?:-[A-Za-z0-9]+(?:[.-][A-Za-z0-9]+)*)?$")
            .is_match(version)
    {
        return Err("Flutter sürümü için 1.2.3 veya 1.2.3-beta.1 biçimini kullanın.".into());
    }
    if !apple
        && snapshot.kind != ProjectKind::Flutter
        && !rx(r"^[A-Za-z0-9][A-Za-z0-9._+\-]{0,127}$").is_match(version)
    {
        return Err("Sürüm 1–128 karakter uzunluğunda olmalı ve harf, rakam, nokta, tire, alt çizgi veya artı işareti içermelidir.".into());
    }
    if !editable_build {
        return Ok(());
    }
    if android || snapshot.kind == ProjectKind::Flutter {
        let valid = build.parse::<u32>().is_ok_and(|number| {
            (1..=2_100_000_000).contains(&number) && number.to_string() == build
        });
        if !valid {
            return Err(
                "Derleme numarası 1 ile 2.100.000.000 arasında bir tam sayı olmalıdır.".into(),
            );
        }
    } else if !rx(r"^[0-9]{1,10}(?:\.[0-9]{1,10}){0,2}$").is_match(build)
        || !build
            .bytes()
            .any(|character| matches!(character, b'1'..=b'9'))
    {
        return Err(
            "iOS derleme numarası bir ila üç sayısal bölüm içermelidir. Örnek: 15 veya 15.1."
                .into(),
        );
    }
    Ok(())
}

struct AndroidProject {
    root: PathBuf,
    name: Option<String>,
    modules: Vec<GradleModule>,
}

struct GradleModule {
    path: PathBuf,
    name: String,
    text: String,
}

fn discover_android(root: &Path, nested_first: bool) -> Option<AndroidProject> {
    let nested = root.join("android");
    let candidates = if nested_first {
        [nested.as_path(), root]
    } else {
        [root, nested.as_path()]
    };
    for base in candidates {
        if !inside_directory(root, base) {
            continue;
        }
        let settings = ["settings.gradle.kts", "settings.gradle"]
            .iter()
            .find_map(|name| read_inside(root, &base.join(name)));
        let is_gradle_root = settings.is_some()
            || ["gradlew", "gradlew.bat", "build.gradle", "build.gradle.kts"]
                .iter()
                .any(|name| base.join(name).is_file());
        if !is_gradle_root {
            continue;
        }
        let mut candidates = BTreeSet::new();
        candidates.insert(base.to_path_buf());
        for entry in WalkDir::new(base)
            .min_depth(1)
            .max_depth(4)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|entry| {
                project_entry(entry) && (entry.depth() == 0 || entry.file_name() != "android")
            })
            .filter_map(Result::ok)
        {
            if entry.file_type().is_file()
                && matches!(
                    entry.file_name().to_str(),
                    Some("build.gradle" | "build.gradle.kts")
                )
            {
                if let Some(parent) = entry.path().parent() {
                    candidates.insert(parent.to_path_buf());
                }
            }
        }
        let remapped = settings
            .as_deref()
            .map_or_else(HashMap::new, |source| mapped_gradle_modules(base, source));
        candidates.extend(remapped.keys().cloned());
        let mut modules = Vec::new();
        for folder in candidates {
            let Some((path, text)) = ["build.gradle.kts", "build.gradle"]
                .iter()
                .find_map(|file| {
                    let path = folder.join(file);
                    let text = read_inside(root, &path)?;
                    Some((path, text))
                })
            else {
                continue;
            };
            if !is_android_application(root, &folder, &text) {
                continue;
            }
            let name = if let Some(name) = remapped.get(&folder) {
                name.clone()
            } else {
                let relative = folder.strip_prefix(base).ok()?;
                let mut name = String::from(":");
                name.push_str(
                    &relative
                        .iter()
                        .map(|segment| segment.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join(":"),
                );
                name
            };
            modules.push(GradleModule { path, name, text });
        }
        modules.sort_by(|left, right| {
            (left.name != ":app")
                .cmp(&(right.name != ":app"))
                .then(left.name.cmp(&right.name))
        });
        if !modules.is_empty() {
            let name = settings.as_deref().and_then(|text| {
                let clean = without_comments(text);
                let pattern =
                    rx(r#"(?m)^[\t ]*rootProject\.name[\t ]*=[\t ]*["']([^"'\r\n]+)["']"#);
                pattern
                    .captures(&clean)
                    .and_then(|capture| capture.get(1))
                    .map(|value| value.as_str().to_owned())
            });
            return Some(AndroidProject {
                root: base.to_path_buf(),
                name,
                modules,
            });
        }
    }
    None
}

fn mapped_gradle_modules(base: &Path, settings: &str) -> HashMap<PathBuf, String> {
    let clean = without_comments(settings);
    let assignment = rx(
        r#"(?m)^[\t ]*project\([\t ]*["'](:[A-Za-z0-9_.:\-]+)["'][\t ]*\)\.projectDir[\t ]*=[\t ]*file\([\t ]*["']([^"'\r\n]+)["']"#,
    );
    assignment
        .captures_iter(&clean)
        .filter_map(|capture| {
            let path = Path::new(capture.get(2)?.as_str());
            if !path.components().all(|part| {
                matches!(
                    part,
                    std::path::Component::Normal(_) | std::path::Component::CurDir
                )
            }) {
                return None;
            }
            Some((base.join(path), capture.get(1)?.as_str().into()))
        })
        .collect()
}

fn is_android_application(root: &Path, folder: &Path, source: &str) -> bool {
    let clean = without_comments(source);
    if applies_android_plugin(&clean, "application") {
        return true;
    }
    !applies_android_plugin(&clean, "library")
        && read_inside(root, &folder.join("src/main/AndroidManifest.xml"))
            .as_deref()
            .is_some_and(|manifest| rx(r"<application(?:\s|/?>)").is_match(manifest))
}

fn applies_android_plugin(source: &str, suffix: &str) -> bool {
    let plugin = rx(&format!(
        r#"(?m)(?:(?:\bid[\t ]*\(?[\t ]*|\bapply(?:[\t ]+plugin[\t ]*:|[\t ]*\([\t ]*(?:plugin[\t ]*=)?)[\t ]*)["']com\.android\.{suffix}["']|\balias[\t ]*\([\t ]*libs\.plugins\.[^\r\n)]*(?i:{suffix})\b)(?P<options>[^\r\n;}}]+)?"#,
    ));
    let declaration_only = rx(r"\bapply[\t ]+false\b");
    let applied = plugin.captures_iter(source).any(|capture| {
        !capture
            .name("options")
            .is_some_and(|options| declaration_only.is_match(options.as_str()))
    });
    applied
}

fn gradle_document(path: PathBuf, text: String) -> Option<Document> {
    let clean = without_comments(&text);
    let mut fields = gradle_fields(&clean, "versionName", FieldKind::Version);
    fields.extend(gradle_fields(&clean, "versionCode", FieldKind::Build));
    if fields.is_empty() {
        return None;
    }
    Some(Document {
        path,
        label: "Android Gradle sürümü",
        text,
        fields,
    })
}

fn gradle_fields(source: &str, key: &str, kind: FieldKind) -> Vec<Field> {
    let pattern = rx(&format!(
        r#"(?m)(?:^|[;{{}}])[\t ]*{}\b(?:[\t ]*=[\t ]*|[\t ]+)(?P<value>[^;}}\r\n]+)"#,
        regex::escape(key)
    ));
    pattern
        .captures_iter(source)
        .filter_map(|capture| {
            let value = capture.name("value")?;
            let (trimmed, start) = trim_at(value.as_str(), value.start());
            if trimmed.is_empty() {
                return None;
            }
            let (value, range) = unquote(trimmed, start);
            let editable = match kind {
                FieldKind::Version => {
                    trimmed != value && rx(r"^[A-Za-z0-9][A-Za-z0-9._+\-]*$").is_match(value)
                }
                FieldKind::Build => trimmed == value && rx(r"^[0-9]+$").is_match(value),
                FieldKind::Combined => false,
            };
            Some(Field {
                kind,
                value: value.into(),
                range: editable.then_some(range),
            })
        })
        .collect()
}

fn android_identifiers(source: &str) -> Vec<String> {
    let clean = without_comments(source);
    let id = rx(
        r#"(?m)(?:^|[;{}])[\t ]*applicationId\b(?:[\t ]*=[\t ]*|[\t ]+)["']([A-Za-z0-9_.]+)["']"#,
    );
    id.captures_iter(&clean)
        .filter_map(|capture| Some(capture.get(1)?.as_str().to_owned()))
        .collect()
}

#[derive(Default)]
struct XcodeDiscovery {
    projects: Vec<XcodeProject>,
    project_files: Vec<(PathBuf, String)>,
}

fn discover_xcode(root: &Path, nested_project: bool) -> XcodeDiscovery {
    let nested = root.join("ios");
    let base = if nested_project {
        nested.as_path()
    } else {
        root
    };
    if !inside_directory(root, base) {
        return XcodeDiscovery::default();
    }
    let mut discovery = XcodeDiscovery::default();
    let mut workspaces = Vec::new();
    let mut projects = Vec::new();
    for entry in WalkDir::new(base)
        .min_depth(1)
        .max_depth(5)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| project_entry(entry) && !entry.ancestors_are_xcode_packages())
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_dir() {
            continue;
        }
        let path = entry.path();
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("xcodeproj") => {
                let pbx = path.join("project.pbxproj");
                let Some(text) = read_inside(root, &pbx) else {
                    continue;
                };
                if !nested_project && clearly_not_ios(&text) {
                    continue;
                }
                let mut schemes = shared_schemes(root, path);
                if schemes.is_empty() {
                    schemes = application_target_names(&text);
                }
                if schemes.is_empty() {
                    schemes.extend(
                        path.file_stem()
                            .and_then(|stem| stem.to_str())
                            .map(str::to_owned),
                    );
                }
                projects.push((path.to_path_buf(), schemes));
                discovery.project_files.push((pbx, text));
            }
            Some("xcworkspace")
                if read_inside(root, &path.join("contents.xcworkspacedata")).is_some() =>
            {
                workspaces.push(path.to_path_buf());
            }
            _ => {}
        }
    }
    for workspace in &workspaces {
        let mut schemes = shared_schemes(root, workspace);
        if let Some(content) = read_inside(root, &workspace.join("contents.xcworkspacedata")) {
            let reference = rx(r#"location[\t ]*=[\t ]*"group:([^"]+\.xcodeproj)""#);
            let base = workspace.parent().unwrap_or(root);
            for relative in reference
                .captures_iter(&content)
                .filter_map(|capture| capture.get(1))
            {
                let path = base.join(relative.as_str()).canonicalize().ok();
                if let Some((_, targets)) = projects
                    .iter()
                    .find(|(project, _)| path.as_ref() == Some(project))
                {
                    schemes.extend(targets.iter().cloned());
                }
            }
            if schemes.is_empty() && projects.len() == 1 {
                schemes.extend(projects[0].1.iter().cloned());
            }
        }
        schemes.sort();
        schemes.dedup();
        if projects.is_empty() && schemes.is_empty() {
            continue;
        }
        discovery.projects.push(XcodeProject {
            path: relative_display(root, workspace),
            schemes,
        });
    }
    for (path, schemes) in projects {
        discovery.projects.push(XcodeProject {
            path: relative_display(root, &path),
            schemes,
        });
    }
    discovery
}

trait XcodeAncestor {
    fn ancestors_are_xcode_packages(&self) -> bool;
}

impl XcodeAncestor for DirEntry {
    fn ancestors_are_xcode_packages(&self) -> bool {
        self.path()
            .ancestors()
            .skip(1)
            .take(self.depth().saturating_sub(1))
            .any(|ancestor| {
                matches!(
                    ancestor.extension().and_then(|ext| ext.to_str()),
                    Some("xcodeproj" | "xcworkspace")
                )
            })
    }
}

fn clearly_not_ios(source: &str) -> bool {
    let clean = without_comments(source);
    let apple_mobile = rx(r"(?i)\b(iphoneos|iphonesimulator|iphoneos_deployment_target)\b");
    let other_platform = rx(r"(?i)\b(macOSX|appletvos|xros|watchos)\b");
    !apple_mobile.is_match(&clean) && other_platform.is_match(&clean)
}

fn shared_schemes(root: &Path, package: &Path) -> Vec<String> {
    let directory = package.join("xcshareddata/xcschemes");
    let mut schemes = Vec::new();
    if inside_directory(root, &directory) {
        if let Ok(entries) = fs::read_dir(directory) {
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                if path
                    .extension()
                    .is_some_and(|extension| extension == "xcscheme")
                    && inside_file(root, &path)
                {
                    if let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) {
                        schemes.push(name.to_owned());
                    }
                }
            }
        }
    }
    schemes.sort();
    schemes
}

struct XcodeObject<'a> {
    id: &'a str,
    body: &'a str,
    range: Range<usize>,
}

fn xcode_objects<'a>(source: &'a str, section: &str) -> Vec<XcodeObject<'a>> {
    let begin = format!("/* Begin {section} section */");
    let end = format!("/* End {section} section */");
    let Some(start) = source.find(&begin) else {
        return Vec::new();
    };
    let Some(end) = source[start..].find(&end).map(|offset| start + offset) else {
        return Vec::new();
    };
    let pattern = rx(
        r"(?m)^(?P<indent>[\t ]*)(?P<id>[a-zA-Z0-9]{24})(?:[\t ]*/\*[^\r\n]*?\*/)?[\t ]*=[\t ]*\{(?:(?P<inline>[^\r\n]*)\};)?[\t ]*\r?$",
    );
    pattern
        .captures_iter(&source[start..end])
        .filter_map(|captures| {
            let prefix = captures.name("indent")?.as_str();
            let id = captures.name("id")?.as_str();
            if let Some(inline) = captures.name("inline") {
                let range = start + inline.start()..start + inline.end();
                return Some(XcodeObject {
                    id,
                    body: &source[range.clone()],
                    range,
                });
            }
            let body_start = start + captures.get(0)?.end();
            let mut size = 0;
            for line in source[body_start..end].split_inclusive('\n') {
                if line
                    .strip_prefix(prefix)
                    .is_some_and(|ending| ending.trim_end() == "};")
                {
                    let range = body_start..body_start + size;
                    return Some(XcodeObject {
                        id,
                        body: &source[range.clone()],
                        range,
                    });
                }
                size += line.len();
            }
            None
        })
        .collect()
}

fn application_target_names(source: &str) -> Vec<String> {
    let mut names = BTreeSet::new();
    for object in xcode_objects(source, "PBXNativeTarget") {
        let body = without_comments(object.body);
        let targets = xcode_values(&body, "productType");
        if targets
            .iter()
            .any(|(name, _)| name == "com.apple.product-type.application")
        {
            if let Some((name, _)) = xcode_values(&body, "name").into_iter().next() {
                names.insert(name);
            }
        }
    }
    names.into_iter().collect()
}

fn shipping_xcode_ranges(source: &str) -> Option<Vec<Range<usize>>> {
    let projects = xcode_objects(source, "PBXProject");
    let targets = xcode_objects(source, "PBXNativeTarget");
    let lists = xcode_objects(source, "XCConfigurationList");
    let configs = xcode_objects(source, "XCBuildConfiguration");
    if lists.is_empty() || configs.is_empty() {
        return None;
    }

    let mut selected_lists = BTreeSet::new();
    for object in projects.iter().chain(targets.iter().filter(|object| {
        let clean = without_comments(object.body);
        xcode_values(&clean, "productType")
            .into_iter()
            .any(|(value, _)| {
                value.starts_with("com.apple.product-type.application")
                    || value.starts_with("com.apple.product-type.app-extension")
                    || value.starts_with("com.apple.product-type.watchkit")
                    || value.starts_with("com.apple.product-type.extensionkit-extension")
            })
    })) {
        let clean = without_comments(object.body);
        for (list, _) in xcode_values(&clean, "buildConfigurationList") {
            selected_lists.insert(list);
        }
    }
    let mut selected_configs = BTreeSet::new();
    let config_ids = rx(r"(?m)^[\t ]*([a-zA-Z0-9]{24})[\t ]*,");
    for list in lists.iter().filter(|list| selected_lists.contains(list.id)) {
        let clean = without_comments(list.body);
        selected_configs.extend(
            config_ids
                .captures_iter(&clean)
                .filter_map(|capture| capture.get(1))
                .map(|id| id.as_str().to_owned()),
        );
    }
    Some(
        configs
            .into_iter()
            .filter(|config| selected_configs.contains(config.id))
            .map(|config| config.range)
            .collect(),
    )
}

fn xcode_values(source: &str, key: &str) -> Vec<(String, Range<usize>)> {
    let pattern = rx(&format!(
        r"(?m)(?:^|[;{{}}])[\t ]*{}[\t ]*=[\t ]*(?P<value>[^;\r\n]+);",
        regex::escape(key)
    ));
    pattern
        .captures_iter(source)
        .filter_map(|captures| {
            let candidate = captures.name("value")?;
            let (candidate, start) = trim_at(candidate.as_str(), candidate.start());
            if candidate.is_empty() {
                return None;
            }
            let (value, range) = unquote(candidate, start);
            Some((value.into(), range))
        })
        .collect()
}

fn xcode_identifiers(source: &str) -> Vec<String> {
    let clean = without_comments(source);
    let ranges = shipping_xcode_ranges(source);
    xcode_values(&clean, "PRODUCT_BUNDLE_IDENTIFIER")
        .into_iter()
        .filter(|(value, range)| {
            in_ranges(&ranges, range.start) && rx(r"^[A-Za-z0-9][A-Za-z0-9.\-]*$").is_match(value)
        })
        .map(|(value, _)| value)
        .collect()
}

fn collect_xcode(root: &Path, path: &Path, source: &str, documents: &mut Vec<Document>) {
    let clean = without_comments(source);
    let ranges = shipping_xcode_ranges(source);
    let mut fields = Vec::new();
    for (key, kind) in [
        ("MARKETING_VERSION", FieldKind::Version),
        ("CURRENT_PROJECT_VERSION", FieldKind::Build),
    ] {
        fields.extend(
            xcode_values(&clean, key)
                .into_iter()
                .filter_map(|(value, range)| {
                    in_ranges(&ranges, range.start).then(|| Field {
                        range: apple_literal(&value, kind).then_some(range),
                        kind,
                        value,
                    })
                }),
        );
    }
    if !fields.is_empty() {
        insert_document(
            documents,
            Document {
                path: path.to_path_buf(),
                label: "Xcode derleme ayarları",
                text: source.into(),
                fields,
            },
        );
    }
    let Some(project_root) = path.parent().and_then(Path::parent) else {
        return;
    };
    let mut plists = BTreeSet::new();
    for (setting, _) in xcode_values(&clean, "INFOPLIST_FILE")
        .into_iter()
        .filter(|(_, range)| in_ranges(&ranges, range.start))
    {
        let setting = [
            "$(SRCROOT)/",
            "${SRCROOT}/",
            "$(PROJECT_DIR)/",
            "${PROJECT_DIR}/",
        ]
        .into_iter()
        .find_map(|prefix| setting.strip_prefix(prefix))
        .unwrap_or(&setting);
        if !setting.contains('$') {
            if let Ok(path) = project_root.join(setting).canonicalize() {
                plists.insert(path);
            }
        }
    }
    if plists.is_empty() {
        let project_name = path.parent().and_then(Path::file_stem);
        if let Some(folder) = project_name {
            let default = project_root.join(folder).join("Info.plist");
            if inside_file(root, &default) {
                plists.insert(default);
            }
        }
        let default = project_root.join("Info.plist");
        if inside_file(root, &default) {
            plists.insert(default);
        }
    }
    for plist in plists {
        if let Some(document) = plist_document(root, plist) {
            insert_document(documents, document);
        }
    }

    let mut xcconfig_names = BTreeSet::new();
    let definitions = xcode_objects(source, "PBXFileReference");
    for (reference, _) in xcode_values(&clean, "baseConfigurationReference")
        .into_iter()
        .filter(|(_, range)| in_ranges(&ranges, range.start))
    {
        let Some(object) = definitions.iter().find(|object| object.id == reference) else {
            continue;
        };
        let body = without_comments(object.body);
        xcconfig_names.extend(
            xcode_values(&body, "path")
                .into_iter()
                .map(|(name, _)| name),
        );
    }
    for relative in xcconfig_names {
        let path = Path::new(&relative);
        if path
            .extension()
            .is_none_or(|extension| extension != "xcconfig")
        {
            continue;
        }
        if let Some(path) = resolve_xcconfig(root, project_root, path) {
            if let Some(document) = xcconfig_document(root, path) {
                insert_document(documents, document);
            }
        }
    }
}

fn resolve_xcconfig(root: &Path, project_root: &Path, relative: &Path) -> Option<PathBuf> {
    let direct = project_root.join(relative);
    if inside_file(root, &direct) {
        return Some(direct);
    }
    let name = relative.file_name()?;
    let mut entries = WalkDir::new(project_root)
        .min_depth(1)
        .max_depth(5)
        .into_iter()
        .filter_entry(project_entry)
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && entry.file_name() == name);
    let entry = entries.next()?;
    entries.next().is_none().then(|| entry.into_path())
}

fn xcconfig_document(root: &Path, path: PathBuf) -> Option<Document> {
    let text = read_inside(root, &path)?;
    let clean = without_comments(&text);
    let mut fields = Vec::new();
    for (key, kind) in [
        ("MARKETING_VERSION", FieldKind::Version),
        ("CURRENT_PROJECT_VERSION", FieldKind::Build),
    ] {
        let pattern = rx(&format!(
            r"(?m)^[\t ]*{}(?:\[[^\]\r\n]+\])*[\t ]*=[\t ]*(?P<value>[^\r\n]+)",
            key
        ));
        fields.extend(pattern.captures_iter(&clean).filter_map(|capture| {
            let candidate = capture.name("value")?;
            let (candidate, start) = trim_at(candidate.as_str(), candidate.start());
            if candidate.is_empty() {
                return None;
            }
            let (value, range) = unquote(candidate, start);
            Some(Field {
                kind,
                value: value.to_owned(),
                range: apple_literal(value, kind).then_some(range),
            })
        }));
    }
    (!fields.is_empty()).then_some(Document {
        path,
        label: "Xcode yapılandırma sürümü",
        text,
        fields,
    })
}

fn plist_document(root: &Path, path: PathBuf) -> Option<Document> {
    let bytes = read_bytes_inside(root, &path)?;
    let plist = plist::Value::from_reader(std::io::Cursor::new(&bytes)).ok()?;
    let dict = plist.as_dictionary()?;
    let text = String::from_utf8(bytes).unwrap_or_default();
    let clean = rx(r"(?s)<!--.*?-->").replace_all(&text, |capture: &regex::Captures<'_>| {
        " ".repeat(capture[0].len())
    });
    let mut fields = Vec::new();
    for (key, kind) in [
        ("CFBundleShortVersionString", FieldKind::Version),
        ("CFBundleVersion", FieldKind::Build),
    ] {
        let Some(value) = dict.get(key).and_then(plist::Value::as_string) else {
            continue;
        };
        let pattern = rx(&format!(
            r"(?s)<key>\s*{}\s*</key>\s*<string>(?P<value>[^<]*)</string>",
            key
        ));
        let mut matches = pattern.captures_iter(&clean);
        let found = matches.next().and_then(|capture| capture.name("value"));
        let range = found.and_then(|capture| {
            let (candidate, start) = trim_at(capture.as_str(), capture.start());
            (candidate == value && apple_literal(value, kind) && matches.next().is_none())
                .then_some(start..start + candidate.len())
        });
        fields.push(Field {
            value: value.to_owned(),
            kind,
            range,
        });
    }
    (!fields.is_empty()).then_some(Document {
        path,
        label: "iOS Info.plist sürümü",
        text,
        fields,
    })
}

fn apple_literal(value: &str, kind: FieldKind) -> bool {
    match kind {
        FieldKind::Version => rx(r"^[0-9]+(?:\.[0-9]+){0,2}$").is_match(value),
        FieldKind::Build => rx(r"^[0-9]+(?:\.[0-9]+){0,2}$").is_match(value),
        FieldKind::Combined => false,
    }
}

fn find_artifacts(inspection: &Inspection) -> Vec<Artifact> {
    let mut folders = vec![
        inspection.root.join("build/release-manager"),
        inspection.root.join("build/ios/ipa"),
        inspection.root.join("build/ios/archive"),
        inspection.root.join("build/app/outputs"),
        inspection.root.join("ios/build"),
    ];
    folders.extend(inspection.android_outputs.iter().cloned());
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for directory in folders {
        if !inside_directory(&inspection.root, &directory) {
            continue;
        }
        let mut walker = WalkDir::new(directory)
            .min_depth(1)
            .max_depth(7)
            .into_iter();
        while let Some(entry) = walker.next() {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            let (platform, artifact_name) =
                match path.extension().and_then(|extension| extension.to_str()) {
                    Some("aab") if entry.file_type().is_file() => (Platform::Android, "AAB"),
                    Some("apk") if entry.file_type().is_file() => (Platform::Android, "APK"),
                    Some("ipa") if entry.file_type().is_file() => (Platform::Ios, "IPA"),
                    Some("xcarchive") if entry.file_type().is_dir() => {
                        walker.skip_current_dir();
                        (Platform::Ios, "Xcode Archive")
                    }
                    _ => continue,
                };
            if !seen.insert(path.to_path_buf()) {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let modified_at = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .and_then(|time| u64::try_from(time.as_millis()).ok())
                .unwrap_or(0);
            let filename = entry.file_name().to_string_lossy();
            result.push(Artifact {
                path: display_path(path),
                label: format!("{artifact_name} · {filename}"),
                platform,
                modified_at,
                size_bytes: metadata.is_file().then_some(metadata.len()),
            });
        }
    }
    result.sort_by(|left, right| {
        right
            .modified_at
            .cmp(&left.modified_at)
            .then(left.path.cmp(&right.path))
    });
    result
}

fn canonical_root(path: &Path) -> Result<PathBuf, String> {
    match path.canonicalize() {
        Ok(path) if path.is_dir() => Ok(path),
        _ => Err("Proje klasörü bulunamadı veya okunamıyor.".into()),
    }
}

fn inside_directory(root: &Path, path: &Path) -> bool {
    path.is_dir()
        && path
            .canonicalize()
            .is_ok_and(|canonical| canonical == path && canonical.starts_with(root))
}

fn inside_file(root: &Path, path: &Path) -> bool {
    path.is_file()
        && path
            .canonicalize()
            .is_ok_and(|canonical| canonical == path && canonical.starts_with(root))
}

fn read_bytes_inside(root: &Path, path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;

    const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
    if !inside_file(root, path) {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    ((bytes.len() as u64) <= MAX_SOURCE_BYTES).then_some(bytes)
}

fn read_inside(root: &Path, path: &Path) -> Option<String> {
    String::from_utf8(read_bytes_inside(root, path)?).ok()
}

fn project_entry(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    let name = entry.file_name().to_string_lossy();
    !entry.file_type().is_symlink()
        && !name.starts_with('.')
        && !matches!(
            name.as_ref(),
            "build"
                | "target"
                | "dist"
                | "node_modules"
                | "Pods"
                | "DerivedData"
                | "Carthage"
                | "SourcePackages"
                | "generated_code"
                | "macos"
                | "windows"
                | "linux"
        )
}

fn file_error(root: &Path, path: &Path, error: std::io::Error) -> String {
    format!(
        "{} dosyasına yazılamadı ({error}).",
        relative_display(root, path)
    )
}

fn relative_display(root: &Path, path: &Path) -> String {
    let Some(relative) = path.strip_prefix(root).ok() else {
        return display_path(path);
    };
    if relative.as_os_str().is_empty() {
        ".".into()
    } else {
        relative
            .iter()
            .map(|part| part.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }
}

fn display_path(path: &Path) -> String {
    dunce::simplified(path).to_string_lossy().into_owned()
}

fn parse_json(source: &str) -> Option<Value> {
    serde_json::from_str(source.trim_start_matches('\u{feff}')).ok()
}

fn has_dependency(package: &Value, name: &str) -> bool {
    ["dependencies", "devDependencies", "peerDependencies"]
        .into_iter()
        .any(|key| package.get(key).and_then(|list| list.get(name)).is_some())
}

fn in_ranges(ranges: &Option<Vec<Range<usize>>>, index: usize) -> bool {
    match ranges {
        Some(ranges) => ranges.iter().any(|range| range.contains(&index)),
        None => true,
    }
}

fn add_identifiers(
    identifiers: &mut Vec<ApplicationId>,
    platform: Platform,
    values: impl IntoIterator<Item = String>,
) {
    for id in values {
        if !identifiers
            .iter()
            .any(|item| item.platform == platform && item.id == id)
        {
            identifiers.push(ApplicationId { platform, id });
        }
    }
}

fn insert_document(documents: &mut Vec<Document>, document: Document) {
    if !documents
        .iter()
        .any(|current| current.path == document.path)
    {
        documents.push(document);
    }
}

fn joined_values(values: BTreeSet<&str>) -> Option<String> {
    (!values.is_empty()).then(|| values.into_iter().collect::<Vec<_>>().join(" / "))
}

fn trim_at(value: &str, start: usize) -> (&str, usize) {
    let leading_trimmed = value.trim_start();
    (
        leading_trimmed.trim_end(),
        start + value.len() - leading_trimmed.len(),
    )
}

fn unquote(value: &str, start: usize) -> (&str, Range<usize>) {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 && matches!(bytes[0], b'"' | b'\'') && bytes.last() == Some(&bytes[0]) {
        return (
            &value[1..value.len() - 1],
            start + 1..start + value.len() - 1,
        );
    }
    (value, start..start + value.len())
}

fn rx(pattern: &str) -> Regex {
    use std::sync::{Mutex, OnceLock};

    static CACHE: OnceLock<Mutex<HashMap<String, Regex>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    cache
        .entry(pattern.into())
        .or_insert_with(|| Regex::new(pattern).expect("internal adapter expression is valid"))
        .clone()
}

// Preserve byte offsets so regex matches can edit the original text without touching formatting.
fn without_comments(source: &str) -> String {
    let mut clean = source.as_bytes().to_vec();
    let mut index = 0;
    while index < clean.len() {
        let rest = &source.as_bytes()[index..];
        if rest.starts_with(b"//") {
            let width = rest
                .iter()
                .position(|byte| matches!(byte, b'\r' | b'\n'))
                .unwrap_or(rest.len());
            clean[index..index + width].fill(b' ');
            index += width;
            continue;
        }
        if rest.starts_with(b"/*") {
            let width = rest[2..]
                .windows(2)
                .position(|bytes| bytes == b"*/")
                .map_or(rest.len(), |offset| offset + 4);
            blank_except_newlines(&mut clean[index..index + width]);
            index += width;
            continue;
        }
        if rest.starts_with(b"\"\"\"") || rest.starts_with(b"'''") {
            let width = rest[3..]
                .windows(3)
                .position(|bytes| bytes == &rest[..3])
                .map_or(rest.len(), |offset| offset + 6);
            blank_except_newlines(&mut clean[index..index + width]);
            index += width;
            continue;
        }
        if matches!(rest[0], b'"' | b'\'') {
            let quote = rest[0];
            index += 1;
            while index < clean.len() && !matches!(clean[index], b'\r' | b'\n') {
                let byte = clean[index];
                index += 1;
                if byte == quote {
                    break;
                }
                if byte == b'\\' && index < clean.len() {
                    index += 1;
                }
            }
            continue;
        }
        index += 1;
    }
    String::from_utf8(clean).expect("masking whole UTF-8 ranges preserves UTF-8")
}

fn blank_except_newlines(bytes: &mut [u8]) {
    for byte in bytes {
        if !matches!(byte, b'\r' | b'\n') {
            *byte = b' ';
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(root: &Path, path: &str, content: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn flutter_preserves_comments_and_leaves_generated_versions_for_flutter() {
        let folder = TempDir::new().unwrap();
        let root = folder.path();
        write(root, "pubspec.yaml", "name: example\r\nversion: '1.2.3+4' # keep\r\ndependencies:\r\n  flutter:\r\n    sdk: flutter\r\n");
        write(
            root,
            "android/local.properties",
            "flutter.versionName=1.2.3\nflutter.versionCode=4\n",
        );
        write(
            root,
            "build/app/outputs/flutter-apk/app-release.apk",
            "binary",
        );
        let found = inspect_project(root).unwrap();
        assert_eq!(found.kind, ProjectKind::Flutter);
        assert_eq!(found.platforms, vec![Platform::Android]);
        assert_eq!(found.artifacts.len(), 1);
        let preview = preview_version(root, "1.3.0", "5").unwrap();
        assert_eq!(preview.changes.len(), 1);
        apply_version(root, &preview).unwrap();
        assert!(fs::read_to_string(root.join("pubspec.yaml"))
            .unwrap()
            .contains("version: '1.3.0+5' # keep\r\n"));
        assert!(fs::read_to_string(root.join("android/local.properties"))
            .unwrap()
            .contains("flutter.versionCode=4"));
    }

    #[test]
    fn gradle_prefers_app_modules_and_preserves_dynamic_or_commented_values() {
        let folder = TempDir::new().unwrap();
        let root = folder.path();
        write(root, "settings.gradle.kts", "rootProject.name = \"Example\"\ninclude(\":phone\")\nproject(\":phone\").projectDir = file(\"modules/mobile\")\n");
        write(
            root,
            "build.gradle.kts",
            "plugins { alias(libs.plugins.android.application) apply false }\nif (project.plugins.hasPlugin(\"com.android.application\")) { }\n",
        );
        write(
            root,
            "modules/mobile/build.gradle.kts",
            r#"
plugins { alias(libs.plugins.android.application) }
android {
    defaultConfig {
        applicationId = "com.example.app"
        versionName = "1.0.0" // intended default
        versionCode = 3
    }
    /* disabled
    versionName = "9.0.0"
    */
    productFlavors {
        create("enterprise") {
            versionCode = providers.gradleProperty("id").get().toInt()
        }
    }
}
"#,
        );
        let found = inspect_project(root).unwrap();
        assert_eq!(found.kind, ProjectKind::Android);
        assert_eq!(found.name, "Example");
        assert_eq!(found.android_modules, vec![":phone"]);
        assert_eq!(found.application_ids[0].id, "com.example.app");
        let preview = preview_version(root, "2.0.0", "8").unwrap();
        apply_version(root, &preview).unwrap();
        let source = fs::read_to_string(root.join("modules/mobile/build.gradle.kts")).unwrap();
        assert!(source.contains(r#"versionName = "2.0.0" // intended default"#));
        assert!(source.contains("versionCode = 8"));
        assert!(source.contains(r#"versionName = "9.0.0""#));
        assert!(source.contains("versionCode = providers.gradleProperty"));
    }

    #[test]
    fn ios_versions_apply_and_stale_previews_are_rejected() {
        let folder = TempDir::new().unwrap();
        let root = folder.path();
        write(
            root,
            "Example.xcodeproj/project.pbxproj",
            r#"
            SDKROOT = iphoneos;
            MARKETING_VERSION = 1.2.3;
            CURRENT_PROJECT_VERSION = 5;
            INFOPLIST_FILE = "Example/Info.plist";
        "#,
        );
        write(
            root,
            "Example/Info.plist",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleShortVersionString</key><string>$(MARKETING_VERSION)</string>
<key>CFBundleVersion</key><string>5</string>
</dict></plist>
"#,
        );
        write(
            root,
            "build/release-manager/ios/one/Test.xcarchive/Info.plist",
            "archive",
        );
        let inspected = inspect_project(root).unwrap();
        assert_eq!(inspected.kind, ProjectKind::Ios);
        assert_eq!(inspected.artifacts.len(), 1);
        assert_eq!(inspected.artifacts[0].size_bytes, None);
        let preview = preview_version(root, "2.0.0", "6.1").unwrap();
        assert_eq!(preview.changes.len(), 2);
        let original = fs::read_to_string(root.join("Example.xcodeproj/project.pbxproj")).unwrap();
        write(
            root,
            "Example.xcodeproj/project.pbxproj",
            &(original + "\n// independent change"),
        );
        assert!(apply_version(root, &preview).is_err());
        assert!(fs::read_to_string(root.join("Example/Info.plist"))
            .unwrap()
            .contains("<string>5</string>"));
        let preview = preview_version(root, "2.0.0", "6.1").unwrap();
        apply_version(root, &preview).unwrap();
        let plist = fs::read_to_string(root.join("Example/Info.plist")).unwrap();
        assert!(plist.contains("<string>6.1</string>"));
        assert!(plist.contains("<string>$(MARKETING_VERSION)</string>"));
    }

    #[test]
    fn react_native_separates_package_version_from_android_release_version() {
        let folder = TempDir::new().unwrap();
        let root = folder.path();
        write(
            root,
            "package.json",
            r#"{"name":"sample","version":"0.0.1","dependencies":{"react-native":"*"}} "#,
        );
        write(root, "android/settings.gradle", "include ':app'");
        write(
            root,
            "android/app/build.gradle",
            r#"apply plugin: "com.android.application"
android {
    defaultConfig { versionName "1.0"; versionCode 1 }
}
"#,
        );
        let found = inspect_project(root).unwrap();
        assert_eq!(found.kind, ProjectKind::ReactNative);
        assert_eq!(found.android_path.as_deref(), Some("android"));
        assert_eq!(found.android_modules, vec![":app"]);
        assert_eq!(found.version_sources[0].label, "JavaScript paket sürümü");
        assert!(!found.version_sources[0].editable);
        let preview = preview_version(root, "1.1.0-rc", "3").unwrap();
        apply_version(root, &preview).unwrap();
        assert!(fs::read_to_string(root.join("package.json"))
            .unwrap()
            .contains(r#""version":"0.0.1""#));
        assert!(fs::read_to_string(root.join("android/app/build.gradle"))
            .unwrap()
            .contains(r#"versionName "1.1.0-rc"; versionCode 3"#));
    }

    #[test]
    fn unknown_or_desktop_only_projects_are_rejected() {
        let folder = TempDir::new().unwrap();
        let root = folder.path();
        write(
            root,
            "Desktop.xcodeproj/project.pbxproj",
            "SDKROOT = macosx;",
        );
        assert!(inspect_project(root).is_err());
    }

    #[test]
    fn android_version_name_only_does_not_require_a_build_number() {
        let folder = TempDir::new().unwrap();
        let root = folder.path();
        write(root, "settings.gradle", "include ':app'");
        write(
            root,
            "app/build.gradle",
            r#"apply plugin: "com.android.application"
android {
    defaultConfig {
        versionName "1.0.0"
        versionCode providers.gradleProperty("versionCode").get().toInteger()
    }
}
"#,
        );
        let preview = preview_version(root, "1.1.0", "").unwrap();
        apply_version(root, &preview).unwrap();
        assert!(fs::read_to_string(root.join("app/build.gradle"))
            .unwrap()
            .contains(r#"versionName "1.1.0""#));
    }

    #[test]
    fn xcode_changes_shipping_targets_and_referenced_configuration_only() {
        let folder = TempDir::new().unwrap();
        let root = folder.path();
        write(
            root,
            "Example.xcodeproj/project.pbxproj",
            r#"
/* Begin PBXFileReference section */
        FAFAFAFAFAFAFAFAFAFAFAFA /* Build.xcconfig */ = {isa = PBXFileReference; path = Build.xcconfig; sourceTree = "<group>"; };
/* End PBXFileReference section */
/* Begin PBXNativeTarget section */
        AAAAAAAAAAAAAAAAAAAAAAAA /* Phone */ = {
            isa = PBXNativeTarget;
            name = Phone;
            buildConfigurationList = BBBBBBBBBBBBBBBBBBBBBBBB /* Build configuration list */;
            productType = "com.apple.product-type.application";
        };
        CCCCAAAAAAAAAAAAAAAAAAAA /* PhoneTests */ = {
            isa = PBXNativeTarget;
            name = PhoneTests;
            buildConfigurationList = DDDDBBBBBBBBBBBBBBBBBBBB;
            productType = "com.apple.product-type.bundle.unit-test";
        };
/* End PBXNativeTarget section */
/* Begin XCBuildConfiguration section */
        EEEEEEEEEEEEEEEEEEEEEEEE = {
            isa = XCBuildConfiguration;
            baseConfigurationReference = FAFAFAFAFAFAFAFAFAFAFAFA /* Build.xcconfig */;
            buildSettings = {
                SDKROOT = iphoneos;
                MARKETING_VERSION = 1.2.3;
            };
            name = Release;
        };
        FFFFEEEEEEEEEEEEEEEEEEEE = {
            isa = XCBuildConfiguration;
            buildSettings = {
                MARKETING_VERSION = 8.8.8;
            };
            name = Release;
        };
/* End XCBuildConfiguration section */
/* Begin XCConfigurationList section */
        BBBBBBBBBBBBBBBBBBBBBBBB = {
            isa = XCConfigurationList;
            buildConfigurations = (
                EEEEEEEEEEEEEEEEEEEEEEEE /* Release */,
            );
        };
        DDDDBBBBBBBBBBBBBBBBBBBB = {
            isa = XCConfigurationList;
            buildConfigurations = (
                FFFFEEEEEEEEEEEEEEEEEEEE /* Release */,
            );
        };
/* End XCConfigurationList section */
"#,
        );
        write(
            root,
            "Config/Build.xcconfig",
            "CURRENT_PROJECT_VERSION = 5 // build",
        );
        write(
            root,
            "Config/Unrelated.xcconfig",
            "CURRENT_PROJECT_VERSION = 9",
        );
        let snapshot = inspect_project(root).unwrap();
        assert_eq!(snapshot.xcode_projects[0].schemes, vec!["Phone"]);
        let preview = preview_version(root, "2.0.0", "6").unwrap();
        assert_eq!(preview.changes.len(), 2);
        apply_version(root, &preview).unwrap();
        assert!(
            fs::read_to_string(root.join("Example.xcodeproj/project.pbxproj"))
                .unwrap()
                .contains("MARKETING_VERSION = 8.8.8")
        );
        assert_eq!(
            fs::read_to_string(root.join("Config/Build.xcconfig")).unwrap(),
            "CURRENT_PROJECT_VERSION = 6 // build"
        );
        assert_eq!(
            fs::read_to_string(root.join("Config/Unrelated.xcconfig")).unwrap(),
            "CURRENT_PROJECT_VERSION = 9"
        );
    }
}
