import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { confirm, open } from '@tauri-apps/plugin-dialog';
import type { BuildNotification, ReleaseApi } from './types';

export const desktop = isTauri();

const desktopApi: ReleaseApi = {
  workspace: () => invoke('workspace'),
  pickFolder: () => open({ directory: true, multiple: false, title: 'Proje klasörünü seç' }),
  pickExportOptions: () => open({
    multiple: false,
    title: 'ExportOptions.plist dosyasını seç',
    filters: [{ name: 'Property list', extensions: ['plist'] }],
  }),
  addProject: (path) => invoke('add_project', { path }),
  selectProject: (projectId) => invoke('select_project', { projectId }),
  removeProject: (projectId) => invoke('remove_project', { projectId }),
  projectDetails: (projectId) => invoke('project_details', { projectId }),
  previewVersion: (projectId, version, buildNumber) => invoke('preview_version', { projectId, version, buildNumber }),
  applyVersion: (projectId) => invoke('apply_version', { projectId }),
  saveChecklist: (projectId, releaseKey, completed) => invoke('save_checklist', { projectId, releaseKey, completed }),
  completedSteps: (projectId, releaseKey) => invoke('checklist_steps', { projectId, releaseKey }),
  setChecklistStep: (projectId, releaseKey, step, done) => invoke('set_checklist_step', { projectId, releaseKey, step, done }),
  savePreparation: (projectId, preparation) => invoke('save_preparation', { projectId, preparation }),
  confirmResetChecklist: () => confirm('Bu sürümün tamamlanan rehber adımları sıfırlanacak.', {
    title: 'Yayın rehberini sıfırla', kind: 'warning', okLabel: 'Sıfırla', cancelLabel: 'Vazgeç',
  }),
  saveNotes: (projectId, releaseKey, notes) => invoke('save_notes', { projectId, releaseKey, notes }),
  generateNotes: (projectId) => invoke('generate_notes', { projectId }),
  confirmReplaceNotes: () => confirm('Git commit’lerinden oluşturulan metin mevcut taslağın yerini alacak.', {
    title: 'Sürüm notları taslağını değiştir', kind: 'warning', okLabel: 'Oluştur', cancelLabel: 'Vazgeç',
  }),
  startBuild: (projectId, targetId, options) => invoke('start_build', { projectId, targetId, options }),
  cancelBuild: (buildId) => invoke('cancel_build', { buildId }),
  activeBuild: () => invoke('active_build'),
  listenBuild: (handler) => listen<BuildNotification>('release://build', ({ payload }) => handler(payload)),
  openArtifact: (projectId, path) => invoke('open_artifact', { projectId, path }),
  revealArtifact: (projectId, path) => invoke('reveal_artifact', { projectId, path }),
  openStore: (platform) => invoke('open_store', { platform }),
  createTag: (projectId, tag) => invoke('create_tag', { projectId, tag }),
  previewReleaseCommit: (projectId) => invoke('preview_release_commit', { projectId }),
  startReleaseCommit: (projectId, stamp, tag) => invoke('start_release_commit', { projectId, stamp, tag }),
  openReleaseApp: (application) => invoke('open_release_app', { application }),
  copyText: (text) => invoke('copy_text', { text }),
};

export function releaseApi(): Promise<ReleaseApi> {
  if (desktop) return Promise.resolve(desktopApi);
  return import('./preview').then(({ previewApi }) => previewApi);
}

export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const previouslyFocused = document.activeElement;
    const input = document.createElement('textarea');
    input.className = 'clipboard-input';
    input.value = text;
    document.body.append(input);
    input.select();
    const copied = document.execCommand('copy');
    input.remove();
    if (previouslyFocused instanceof HTMLElement) previouslyFocused.focus();
    if (!copied) throw new Error('Metin panoya kopyalanamadı.');
  }
}
