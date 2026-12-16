import { useCallback, useEffect, useRef, useState } from 'react';
import {
  ArrowLeft, ChevronRight, ClipboardList, Ellipsis, FileText, FolderOpen, Hammer,
  LayoutDashboard, LoaderCircle, Monitor, Plus, RefreshCw, Tag, Terminal, Trash2,
} from 'lucide-react';
import { desktop, releaseApi } from './api';
import { Builds } from './Builds';
import type { GuideAction } from './checklist';
import { Overview } from './Overview';
import { Checklist, NotesEditor } from './Publishing';
import { Versions } from './Versions';
import { abbreviatedPath, errorMessage, hostNames, isReleaseTarget, projectKinds, releaseIdentity } from './presentation';
import type {
  BuildNotification, BuildOptions, BuildPreparation, BuildRecord, BuildTarget, Notes, ProjectDetails, ProjectRecord, ReleaseApi, Workspace,
} from './types';
import { BrandMark, Button, EmptyPanel, EmptyWorkspace, IconButton, Notice, ProjectGlyph } from './ui';

const pages = {
  overview: { label: 'Genel bakış', icon: LayoutDashboard },
  versions: { label: 'Sürüm yönetimi', icon: Tag },
  builds: { label: 'Derlemeler', icon: Hammer },
  checklist: { label: 'Sürüm rehberi', icon: ClipboardList },
  notes: { label: 'Sürüm notları', icon: FileText },
};
type Page = keyof typeof pages;
const defaultNotes: Notes = { tr: '', en: '' };

export default function App() {
  const [api, setApi] = useState<ReleaseApi | null>(null);
  const [workspace, setWorkspace] = useState<Workspace | null>(null);
  const [workspaceError, setWorkspaceError] = useState<string | null>(null);
  const [inspect, setInspect] = useState<{ id: string; details?: ProjectDetails; error?: string } | null>(null);
  const [page, setPage] = useState<Page>('overview');
  const [targetId, setTargetId] = useState<string | null>(null);
  const [focusedBuildId, setFocusedBuildId] = useState<string | null>(null);
  const [liveBuilds, setLiveBuilds] = useState<Record<string, BuildRecord>>({});
  const [notesDrafts, setNotesDrafts] = useState<Record<string, Notes>>({});
  const [sectionAnchor, setSectionAnchor] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState<ProjectRecord | null>(null);
  const [notice, setNotice] = useState<{ tone: 'error' | 'success'; message: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const guard = useRef(false);
  const detailsRequest = useRef(0);
  const content = useRef<HTMLDivElement>(null);
  const removeDialog = useRef<HTMLDialogElement>(null);
  const selectedId = workspace?.activeProjectId;
  const project = workspace?.projects.find(({ id }) => id === selectedId);
  const details = inspect?.id === selectedId ? inspect?.details : undefined;
  const release = details ? releaseIdentity(details.snapshot) : undefined;
  const localKey = project && release ? JSON.stringify([project.id, release.key]) : null;
  const completed = release ? project?.checklist[release.key] ?? [] : [];
  const savedNotes = release ? project?.notes[release.key] ?? defaultNotes : defaultNotes;
  const notes = localKey ? notesDrafts[localKey] ?? savedNotes : savedNotes;
  const activeBuild = Object.values(liveBuilds).find((record) => record.status === 'running');
  const history = new Map((project?.history ?? []).map((record) => [record.id, record]));
  for (const record of Object.values(liveBuilds)) {
    if (record.projectId === selectedId) history.set(record.id, record);
  }
  const builds = [...history.values()].sort((a, b) => b.startedAt - a.startedAt);

  const reportError = useCallback((error: unknown) => setNotice({ tone: 'error', message: errorMessage(error) }), []);
  const reportSuccess = (message: string) => setNotice({ tone: 'success', message });
  const receiveBuild = useCallback(({ record, line }: BuildNotification) => {
    setLiveBuilds((previous) => {
      const existing = previous[record.id];
      if (existing && existing.status !== 'running' && record.status === 'running') return previous;
      const retained = existing?.lines ?? [];
      let lines = retained;
      if (line) lines = [...retained, line];
      else if (record.lines.length >= retained.length) lines = record.lines;
      else if (record.status !== 'running') {
        const latest = record.lines.at(-1);
        const lastSeen = retained.at(-1);
        if (latest && (latest.at !== lastSeen?.at || latest.text !== lastSeen?.text)) lines = [...retained, latest];
      }
      const next = { ...previous, [record.id]: { ...record, lines: lines.slice(-1800) } };
      if (record.status !== 'running') {
        const recent = Object.values(next).filter((item) => item.projectId === record.projectId).sort((a, b) => b.startedAt - a.startedAt);
        for (const item of recent.slice(16)) delete next[item.id];
      }
      return next;
    });
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    void (async () => {
      try {
        const client = await releaseApi();
        if (cancelled) return;
        setApi(client);
        const unsubscribe = await client.listenBuild(receiveBuild);
        if (cancelled) { unsubscribe(); return; }
        unlisten = unsubscribe;
        const [session, active] = await Promise.all([client.workspace(), client.activeBuild()]);
        if (cancelled) return;
        setWorkspace(session);
        if (active) receiveBuild({ record: active, line: null });
      } catch (error) {
        if (!cancelled) setWorkspaceError(errorMessage(error));
      }
    })();
    return () => { cancelled = true; unlisten?.(); };
  }, [receiveBuild]);

  const loadDetails = useCallback(async (client: ReleaseApi, id: string) => {
    const request = ++detailsRequest.current;
    try {
      const next = await client.projectDetails(id);
      if (request === detailsRequest.current) setInspect({ id, details: next });
    } catch (error) {
      if (request === detailsRequest.current) setInspect({ id, error: errorMessage(error) });
    }
  }, []);

  useEffect(() => {
    setTargetId(null);
    setFocusedBuildId(null);
    if (api && selectedId) void loadDetails(api, selectedId);
    return () => { detailsRequest.current++; };
  }, [api, selectedId, loadDetails]);

  const latestFinished = builds.find((build) => build.status === 'succeeded' || build.status === 'failed' || build.status === 'cancelled');
  const finishedId = latestFinished?.id;
  const liveFinished = finishedId ? liveBuilds[finishedId]?.finishedAt : null;
  const finishedRelease = finishedId ? liveBuilds[finishedId]?.releaseKey : null;
  const refreshSteps = useCallback(async (client: ReleaseApi, projectId: string, releaseKey: string) => {
    const steps = await client.completedSteps(projectId, releaseKey);
    setWorkspace((current) => current && ({
      ...current, projects: current.projects.map((item) => item.id === projectId
        ? { ...item, checklist: { ...item.checklist, [releaseKey]: steps } }
        : item),
    }));
  }, []);

  useEffect(() => {
    if (!api || !selectedId || !liveFinished) return;
    void loadDetails(api, selectedId);
    if (finishedRelease) void refreshSteps(api, selectedId, finishedRelease).catch(reportError);
  }, [api, selectedId, liveFinished, finishedRelease, loadDetails, refreshSteps, reportError]);

  useEffect(() => {
    if (notice?.tone !== 'success') return;
    const timeout = setTimeout(() => setNotice(null), 4400);
    return () => clearTimeout(timeout);
  }, [notice]);

  useEffect(() => {
    if (confirmRemove && !removeDialog.current?.open) removeDialog.current?.showModal();
    else if (!confirmRemove && removeDialog.current?.open) removeDialog.current?.close();
  }, [confirmRemove]);

  useEffect(() => {
    content.current?.scrollTo({ top: 0 });
  }, [page, selectedId]);

  useEffect(() => {
    if (!sectionAnchor) return;
    document.getElementById(sectionAnchor)?.scrollIntoView({ block: 'start' });
    setSectionAnchor(null);
  }, [page, sectionAnchor]);

  async function run<T>(operation: (client: ReleaseApi) => Promise<T>) {
    if (!api || guard.current) return undefined;
    setBusy(true);
    guard.current = true;
    try {
      const value = await operation(api);
      return { value };
    } catch (error) {
      reportError(error);
      return undefined;
    } finally {
      guard.current = false;
      setBusy(false);
    }
  }

  async function addProject() {
    const result = await run(async (client) => {
      const path = await client.pickFolder();
      return path ? client.addProject(path) : null;
    });
    if (result?.value) {
      setWorkspace(result.value);
      setWorkspaceError(null);
      setPage('overview');
      setNotice(null);
    }
  }

  async function switchProject(id: string) {
    if (id === selectedId) return;
    const result = await run((client) => client.selectProject(id));
    if (result) {
      setWorkspace(result.value);
      setPage('overview');
      setNotice(null);
    }
  }

  async function removeProject(id: string) {
    const result = await run((client) => client.removeProject(id));
    setConfirmRemove(null);
    if (result) {
      setWorkspace(result.value);
      setPage('overview');
      reportSuccess('Proje çalışma alanından kaldırıldı.');
    }
  }

  async function refresh() {
    if (selectedId) await run((client) => loadDetails(client, selectedId));
    else {
      const result = await run((client) => client.workspace());
      if (result) {
        setWorkspace(result.value);
        setWorkspaceError(null);
      }
    }
  }

  function updateProject(id: string, apply: (project: ProjectRecord) => ProjectRecord) {
    setWorkspace((current) => current && ({
      ...current, projects: current.projects.map((item) => item.id === id ? apply(item) : item),
    }));
  }

  async function toggleStep(step: string) {
    if (!project || !release) return;
    const result = await run((client) => client.setChecklistStep(project.id, release.key, step, !completed.includes(step)));
    if (result) {
      updateProject(project.id, (item) => ({ ...item, checklist: { ...item.checklist, [release.key]: result.value } }));
    }
  }

  async function resetChecklist() {
    if (!project || !release) return;
    const result = await run(async (client) => {
      if (!await client.confirmResetChecklist()) return false;
      await client.saveChecklist(project.id, release.key, []);
      return true;
    });
    if (result?.value) {
      updateProject(project.id, (item) => ({ ...item, checklist: { ...item.checklist, [release.key]: [] } }));
    }
  }

  async function updatePreparation(preparation: BuildPreparation) {
    if (!project) return;
    const result = await run((client) => client.savePreparation(project.id, preparation));
    if (result) updateProject(project.id, (item) => ({ ...item, preparation }));
  }

  function showJob(record: BuildRecord, selectTarget = true) {
    receiveBuild({ record, line: null });
    if (selectTarget) setTargetId(record.targetId);
    setFocusedBuildId(record.id);
    setPage('builds');
  }

  async function startBuild(id: string, options: BuildOptions) {
    if (!project) return;
    const result = await run((client) => client.startBuild(project.id, id, options));
    if (result) showJob(result.value);
  }

  function guideAction(action: GuideAction) {
    if (!project || !details) return;
    switch (action.kind) {
      case 'target': {
        const target = details.targets.find(({ id }) => id === action.targetId);
        if (!target?.enabled) return;
        if (target.requiresSimulator || target.schemes.length > 1 || (target.modules?.length ?? 0) > 1
          || (target.id === 'ios-archive' && !target.defaultScheme)) {
          showBuilds(target);
        } else {
          void startBuild(target.id, {
            ...(isReleaseTarget(target.id) ? project.preparation : {}), scheme: target.defaultScheme ?? undefined, module: target.defaultModule ?? undefined,
          });
        }
        return;
      }
      case 'versions': setPage('versions'); return;
      case 'notes': setPage('notes'); return;
      case 'commitTag': setPage('versions'); setSectionAnchor('release-commit'); return;
      case 'outputs': setPage('overview'); setSectionAnchor('derleme-ciktilari'); return;
      case 'openStore': void run((client) => client.openStore(action.platform)); return;
      case 'openArtifact': void run((client) => client.openArtifact(project.id, action.path)); return;
      case 'revealArtifact': void run((client) => client.revealArtifact(project.id, action.path)); return;
      case 'xcode':
      case 'transporter':
      case 'transporterStore': {
        const application = action.kind;
        void run((client) => client.openReleaseApp(application));
        return;
      }
    }
  }

  async function copyValue(text: string) {
    const result = await run((client) => client.copyText(text));
    if (result) reportSuccess('Panoya kopyalandı.');
  }

  function showBuilds(target?: BuildTarget) {
    if (target) setTargetId(target.id);
    setPage('builds');
  }

  const projectMenu = useRef<HTMLDetailsElement>(null);
  const isPreview = !desktop && import.meta.env.DEV && new URLSearchParams(location.search).get('preview') === '1';

  return <div className="app-shell">
    <aside className="sidebar" aria-label="Çalışma alanı">
      <div className="brand"><BrandMark /><span>Release Manager<small>Yayın çalışma alanı</small></span></div>
      <div className="sidebar-content">
        <div className="sidebar-label">PROJELER<IconButton label="Proje ekle" disabled={busy || !api} onClick={() => void addProject()}><Plus size={17} /></IconButton></div>
        <div className="project-list">
          {workspace?.projects.map((item) => <button type="button" key={item.id}
            className={`project-link ${item.id === selectedId ? 'project-link-active' : ''}`}
            aria-current={item.id === selectedId ? 'true' : undefined} onClick={() => void switchProject(item.id)} title={item.path} disabled={busy}>
            <ProjectGlyph kind={item.kind} size="small" />
            <span><strong>{item.name}</strong><small>{projectKinds[item.kind].label}</small></span>
            {item.id === selectedId && <ChevronRight size={16} />}
          </button>)}
        </div>
        <nav className="sidebar-nav" aria-label="Proje bölümleri">
          <div className="sidebar-label">YAYIN</div>
          {(Object.entries(pages) as [Page, typeof pages[Page]][]).map(([key, { label, icon: Icon }]) => <button
            type="button" className={`nav-link ${page === key ? 'nav-link-active' : ''}`}
            aria-current={page === key ? 'page' : undefined} key={key} disabled={!project} onClick={() => setPage(key)}>
            <Icon size={17} strokeWidth={1.9} />{label}
          </button>)}
        </nav>
      </div>
      <div className="sidebar-footer">
        <span className="host-icon"><Monitor size={17} /></span>
        <span><strong>{isPreview ? 'Tarayıcı önizlemesi' : 'Yerel çalışma alanı'}</strong><small>{workspace?.host && desktop ? hostNames[workspace.host] : desktop ? 'Masaüstü' : 'Tarayıcı'}</small></span>
        <span className="sidebar-status" aria-hidden="true" />
      </div>
    </aside>

    <main className="main-shell">
      <header className="topbar">
        <div className="breadcrumbs">
          <FolderOpen size={17} aria-hidden="true" />
          <span title={project?.path ?? 'Çalışma alanı'}>{project?.name ?? 'Çalışma alanı'}</span>
          {project && <><ChevronRight size={15} aria-hidden="true" /><strong>{pages[page].label}</strong></>}
        </div>
        <div className="top-actions">
          {activeBuild && <Button className="active-build-link" variant="quiet" onClick={async () => {
            if (activeBuild.projectId !== selectedId) await switchProject(activeBuild.projectId);
            setFocusedBuildId(activeBuild.id);
            setPage('builds');
          }}><Terminal /> <span>Derleme çalışıyor</span></Button>}
          {project ? <>
            <IconButton label="Projeyi yenile" onClick={() => void refresh()} disabled={busy}><RefreshCw size={18} /></IconButton>
            <details className="project-menu" ref={projectMenu}>
              <summary className="icon-button" aria-label="Proje işlemleri" title="Proje işlemleri"><Ellipsis size={20} /></summary>
              <div className="project-menu-items">
                <button type="button" onClick={() => {
                  if (projectMenu.current) projectMenu.current.open = false;
                  void copyValue(project.path);
                }}><FolderOpen size={16} /> Proje yolunu kopyala</button>
                <button type="button" onClick={() => {
                  if (projectMenu.current) projectMenu.current.open = false;
                  setConfirmRemove(project);
                }} disabled={busy || activeBuild?.projectId === project.id}><Trash2 size={16} /> Çalışma alanından kaldır</button>
              </div>
            </details>
          </> : null}
        </div>
      </header>

      <div className="content-scroll" ref={content}>
        <div className="content">
          {notice && <Notice {...notice} dismiss={() => setNotice(null)} />}
          {workspaceError ? <div className="panel"><EmptyPanel icon={FolderOpen} title="Çalışma alanı açılamadı" description={workspaceError} action={<Button onClick={() => void refresh()} disabled={busy || !api}><RefreshCw /> Yeniden dene</Button>} /></div>
            : !workspace ? <div className="initial-loading" role="status"><LoaderCircle className="spin" /> Çalışma alanı açılıyor…</div>
            : !project ? <EmptyWorkspace addProject={() => void addProject()} isDesktop={desktop || isPreview} />
            : !details && inspect?.id === project.id && inspect.error ? <div className="panel"><EmptyPanel icon={FolderOpen} title="Proje klasörü taranamadı" description={inspect.error} action={<Button onClick={() => void refresh()} disabled={busy}><RefreshCw /> Yeniden tara</Button>} /></div>
            : !details || !release ? <div className="initial-loading" role="status"><LoaderCircle className="spin" /> Proje taranıyor…</div>
            : <>
              {page === 'overview' && <Overview details={details} completed={completed} lastBuild={latestFinished}
                showVersions={() => setPage('versions')} showBuilds={showBuilds} showChecklist={() => setPage('checklist')}
                toggleStep={toggleStep} openArtifact={(path) => void run((client) => client.openArtifact(project.id, path))}
                revealArtifact={(path) => void run((client) => client.revealArtifact(project.id, path))}
                openStore={(platform) => void run((client) => client.openStore(platform))} />}
              {page === 'versions' && <Versions key={`${project.id}:${release.key}`} details={details}
                busy={busy || activeBuild?.projectId === project.id} commitBusy={busy || Boolean(activeBuild)}
                canSync={!activeBuild && details.targets.some(({ id, enabled }) => id === 'dependencies' && enabled)}
                onPreview={async (version, buildNumber) => (await run((client) => client.previewVersion(project.id, version, buildNumber)))?.value}
                onApply={async (sync) => {
                  const result = await run(async (client) => {
                    const next = await client.applyVersion(project.id);
                    detailsRequest.current++;
                    setInspect({ id: project.id, details: next });
                    reportSuccess('Sürüm dosyalara uygulandı.');
                    void refreshSteps(client, project.id, releaseIdentity(next.snapshot).key).catch(reportError);
                    if (sync) {
                      try {
                        showJob(await client.startBuild(project.id, 'dependencies', {}));
                      } catch (error) {
                        reportError(`Sürüm dosyalara uygulandı. Flutter Pub Get başlatılamadı: ${errorMessage(error)}`);
                      }
                    }
                  });
                  return Boolean(result);
                }}
                onPreviewCommit={async () => (await run((client) => client.previewReleaseCommit(project.id)))?.value}
                onCommit={async (stamp, tag) => {
                  const result = await run((client) => client.startReleaseCommit(project.id, stamp, tag));
                  if (result) showJob(result.value, false);
                  return Boolean(result);
                }}
                onTag={async (tag) => {
                  const result = await run(async (client) => {
                    await client.createTag(project.id, tag);
                    await loadDetails(client, project.id);
                  });
                  if (result) reportSuccess(`Yerel Git etiketi oluşturuldu · ${tag}`);
                  return Boolean(result);
                }} />}
              {page === 'builds' && <Builds key={project.id} targets={details.targets}
                builds={builds} targetId={targetId} setTargetId={setTargetId}
                busy={busy || Boolean(activeBuild && activeBuild.projectId !== project.id)} kind={details.snapshot.kind}
                active={activeBuild?.projectId === project.id ? activeBuild : undefined} focusedBuildId={focusedBuildId} focusBuild={setFocusedBuildId}
                preparation={project.preparation} setPreparation={(next) => void updatePreparation(next)}
                pickExportOptions={async () => (await run((client) => client.pickExportOptions()))?.value ?? null}
                copyText={(text) => void copyValue(text)} start={(id, options) => void startBuild(id, options)}
                cancel={() => { if (activeBuild) void run((client) => client.cancelBuild(activeBuild.id)); }} />}
              {page === 'checklist' && workspace && <Checklist details={details} host={workspace.host} completed={completed} releaseKey={release.key}
                busy={busy} buildRunning={Boolean(activeBuild)} toggle={(step) => void toggleStep(step)} reset={() => void resetChecklist()}
                onAction={guideAction} onCopy={(text) => void copyValue(text)} />}
              {page === 'notes' && localKey && <NotesEditor notes={notes} saved={savedNotes} busy={busy} gitAvailable={Boolean(details.git.branch)}
                onChange={(next) => setNotesDrafts((all) => ({ ...all, [localKey]: next }))}
                onCopy={(text) => void copyValue(text)}
                onGenerate={async () => {
                  const result = await run(async (client) => {
                    if ((notes.tr || notes.en) && !await client.confirmReplaceNotes()) return null;
                    return client.generateNotes(project.id);
                  });
                  const generated = result?.value;
                  if (generated) setNotesDrafts((all) => ({ ...all, [localKey]: generated }));
                }}
                onSave={async () => {
                  const result = await run((client) => client.saveNotes(project.id, release.key, notes));
                  if (!result) return;
                  updateProject(project.id, (item) => ({ ...item, notes: { ...item.notes, [release.key]: notes } }));
                  reportSuccess('Sürüm notları kaydedildi.');
                }} />}
            </>}
        </div>
      </div>
    </main>

    <dialog className="confirm-dialog" ref={removeDialog} onClose={() => setConfirmRemove(null)}>
      {confirmRemove && <>
        <h2>Projeyi çalışma alanından kaldır</h2>
        <p><strong>{confirmRemove.name}</strong> için kayıtlı yayın verileri çalışma alanından kaldırılacak.</p>
        <p className="dialog-path">{abbreviatedPath(confirmRemove.path)}</p>
        <div className="section-actions">
          <Button onClick={() => setConfirmRemove(null)} disabled={busy}><ArrowLeft /> Vazgeç</Button>
          <Button variant="danger" onClick={() => void removeProject(confirmRemove.id)} disabled={busy}><Trash2 /> Projeyi kaldır</Button>
        </div>
      </>}
    </dialog>
  </div>;
}
