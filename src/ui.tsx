import type { ButtonHTMLAttributes, ReactNode } from 'react';
import {
  Apple, ArrowDownToLine, Box, Check, CircleAlert, CircleCheck, CodeXml,
  FileText, FlaskConical, FolderOpen, PackageOpen, Plus, Smartphone, Terminal,
  X,
} from 'lucide-react';
import { abbreviatedPath, artifactSize, buildStatus, filename, formatDate, platformName, projectKinds } from './presentation';
import type { Artifact, BuildStatus, BuildTarget, ProjectKind } from './types';

export function Button({ variant = 'secondary', className = '', ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: 'primary' | 'secondary' | 'quiet' | 'danger';
}) {
  return <button type="button" className={`button button-${variant} ${className}`} {...rest} />;
}

export function IconButton({ label, className = '', ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { label: string }) {
  return <button type="button" title={label} aria-label={label} className={`icon-button ${className}`} {...rest} />;
}

export function Glyph({ children, color = 'teal', size = 'normal' }: {
  children: ReactNode;
  color?: string;
  size?: 'normal' | 'small' | 'large';
}) {
  return <span className={`glyph glyph-${color} glyph-${size}`} aria-hidden="true">{children}</span>;
}

export function ProjectGlyph({ kind, size = 'normal' }: { kind: ProjectKind; size?: 'normal' | 'small' | 'large' }) {
  const { icon: Icon, color } = projectKinds[kind];
  return <Glyph color={color} size={size}><Icon /></Glyph>;
}

export function Pill({ children, color = 'neutral', dot = false }: { children: ReactNode; color?: string; dot?: boolean }) {
  return <span className={`pill pill-${color}`}>{dot && <span className="pill-dot" aria-hidden="true" />}{children}</span>;
}

export function StatusPill({ status }: { status: BuildStatus }) {
  const { text, color } = buildStatus[status];
  return <Pill color={color} dot>{text}</Pill>;
}

export function PlatformIcon({ platform }: { platform: 'ios' | 'android' }) {
  return platform === 'ios' ? <Apple /> : <Smartphone />;
}

export function TargetGlyph({ target }: { target: BuildTarget }) {
  if (target.platform) {
    return <Glyph color={target.platform === 'ios' ? 'lilac' : 'green'}><PlatformIcon platform={target.platform} /></Glyph>;
  }
  const icons = { test: FlaskConical, analyze: CodeXml, dependencies: ArrowDownToLine } as const;
  const Icon = icons[target.id as keyof typeof icons] ?? Terminal;
  return <Glyph color="blue"><Icon /></Glyph>;
}

export function BrandMark() {
  return <span className="brand-mark" aria-hidden="true"><PackageOpen size={22} strokeWidth={1.9} /></span>;
}

export function PageTitle({ title, description, actions }: {
  title: string;
  description: string;
  actions?: ReactNode;
}) {
  return <div className="page-title">
    <div><h1>{title}</h1><p>{description}</p></div>
    {actions && <div className="page-actions">{actions}</div>}
  </div>;
}

export function SectionHead({ title, detail, action }: { title: string; detail?: string; action?: ReactNode }) {
  return <div className="section-head">
    <div><h2>{title}</h2>{detail && <p>{detail}</p>}</div>
    {action}
  </div>;
}

export function EmptyPanel({ icon = Box, title, description, action }: {
  icon?: typeof Box;
  title: string;
  description?: string;
  action?: ReactNode;
}) {
  const Icon = icon;
  return <div className="empty-panel">
    <Glyph size="large" color="neutral"><Icon /></Glyph>
    <h3>{title}</h3>
    {description && <p>{description}</p>}
    {action}
  </div>;
}

export function EmptyWorkspace({ addProject, isDesktop }: { addProject: () => void; isDesktop: boolean }) {
  return <div className="empty-workspace">
    <div className="empty-art" aria-hidden="true">
      <div className="empty-grid" />
      <div className="empty-tile empty-tile-left"><CodeXml /></div>
      <div className="empty-tile empty-tile-right"><Smartphone /></div>
      <div className="empty-main-icon"><FolderOpen /></div>
    </div>
    <h1>İlk projenizi ekleyin</h1>
    <p>Proje klasörünüzü seçin. Sürümü, derleme hedeflerini ve yayın durumunu bir arada takip edin.</p>
    <Button variant="primary" onClick={addProject}><Plus /> Proje ekle</Button>
    <div className="supported-kinds" aria-label="Desteklenen proje türleri">
      {Object.entries(projectKinds).map(([key, { icon: Icon, label }]) => <span key={key}><Icon size={15} />{label}</span>)}
    </div>
    {!isDesktop && <span className="browser-hint">Yerel klasör erişimi için masaüstü uygulamasını kullanın.</span>}
  </div>;
}

export function Notice({ message, tone, dismiss }: {
  message: string;
  tone: 'error' | 'success';
  dismiss: () => void;
}) {
  return <div className={`notice notice-${tone}`} role={tone === 'error' ? 'alert' : 'status'}>
    {tone === 'error' ? <CircleAlert size={18} /> : <CircleCheck size={18} />}
    <p>{message}</p>
    <IconButton label="Bildirimi kapat" onClick={dismiss}><X size={16} /></IconButton>
  </div>;
}

export function ChecklistItem({ title, description, done, onChange }: {
  title: string;
  description?: string;
  done: boolean;
  onChange: () => void;
}) {
  return <label className={`check-item ${done ? 'check-item-done' : ''}`}>
    <input type="checkbox" checked={done} onChange={onChange} />
    <span className="checkmark" aria-hidden="true">{done && <Check size={13} strokeWidth={3} />}</span>
    <span className="check-text"><strong>{title}</strong>{description && <small>{description}</small>}</span>
  </label>;
}

export function Artifacts({ artifacts, open, reveal }: {
  artifacts: Artifact[];
  open: (path: string) => void;
  reveal: (path: string) => void;
}) {
  if (!artifacts.length) {
    return <EmptyPanel icon={PackageOpen} title="Henüz derleme çıktısı yok" description="Projede bulunan AAB, APK, IPA ve Xcode arşivleri burada görünür." />;
  }
  return <div className="table-scroll">
    <table className="data-table">
      <thead><tr><th>Dosya</th><th>Platform</th><th>Boyut</th><th>Son değişiklik</th><th><span className="sr-only">İşlemler</span></th></tr></thead>
      <tbody>
        {artifacts.map((artifact) => <tr key={artifact.path}>
          <td>
            <div className="table-file">
              <Glyph color={artifact.platform === 'ios' ? 'lilac' : 'green'} size="small"><FileText /></Glyph>
              <div>
                <button className="text-button artifact-title" onClick={() => open(artifact.path)} title={artifact.path}>{artifact.label || filename(artifact.path)}</button>
                <span className="table-path" title={artifact.path}>{abbreviatedPath(artifact.path)}</span>
              </div>
            </div>
          </td>
          <td><Pill color={artifact.platform === 'ios' ? 'lilac' : 'green'}>{platformName(artifact.platform)}</Pill></td>
          <td>{artifactSize(artifact)}</td>
          <td>{formatDate(artifact.modifiedAt)}</td>
          <td><IconButton label="Dosya yöneticisinde göster" onClick={() => reveal(artifact.path)}><FolderOpen size={17} /></IconButton></td>
        </tr>)}
      </tbody>
    </table>
  </div>;
}
