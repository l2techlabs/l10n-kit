import { useEffect, useState } from 'react'
import { CheckCircle2, Download, FileSpreadsheet, FolderOpen } from 'lucide-react'
import type { ImportPreview_Serialize, Platform, ProjectInfo_Serialize, TemplateResult } from '@/bindings'
import { Button } from '@/components/ui/button'
import { Dialog, DialogBody, DialogContent, DialogFooter } from '@/components/ui/dialog'
import { Field, Input, NativeSelect } from '@/components/ui/input'
import { api, pickFile, pickFolder } from '@/lib/api'
import { PLATFORMS, PLATFORM_FOLDER_HINT, PLATFORM_LABEL, SHEET_EXTENSIONS, errorMessage } from '@/lib/utils'
import { ErrorText, Warnings } from './Feedback'

type Props = {
  open: boolean
  onOpenChange: (o: boolean) => void
  project: ProjectInfo_Serialize
  /** Opened from the export dialog's "Import first". */
  preset: { platform: Platform; folder: string } | null
}

export function ImportDialog(props: Props) {
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent title="Import strings" description="Read platform files into the project. Nothing is deleted." wide>
        {props.open && <ImportFlow {...props} />}
      </DialogContent>
    </Dialog>
  )
}

function ImportFlow({ project, preset, onOpenChange }: Props) {
  const [platform, setPlatform] = useState<Platform>(preset?.platform ?? 'ios')
  const [folders, setFolders] = useState<Partial<Record<Platform, string>>>(preset ? { [preset.platform]: preset.folder } : {})
  const [sourceLocale, setSourceLocale] = useState('en')
  const [preview, setPreview] = useState<ImportPreview_Serialize | null>(null)
  const [applied, setApplied] = useState<number | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [template, setTemplate] = useState<(TemplateResult & { platform: Platform }) | null>(null)
  // A spreadsheet is one file; every other platform is read from a folder.
  const isFile = platform === 'sheet'
  const folder = folders[platform] ?? ''
  const needsSource = !project.source_locale

  useEffect(() => {
    api.importFolders().then(
      (list) => setFolders((f) => ({ ...Object.fromEntries(list), ...f })),
      () => {},
    )
  }, [])

  const browse = async () => {
    const picked = isFile
      ? await pickFile('Choose the spreadsheet', SHEET_EXTENSIONS, folder || undefined)
      : await pickFolder(`Choose the ${PLATFORM_LABEL[platform]} folder`, folder || undefined)
    if (picked) setFolders((f) => ({ ...f, [platform]: picked }))
  }

  // Sample files in the exact format this platform's import reads, written by the real exporter.
  const downloadTemplate = async () => {
    const parent = await pickFolder(`Choose where to save the ${PLATFORM_LABEL[platform]} template`)
    if (!parent) return
    setError(null)
    try {
      setTemplate({ ...(await api.downloadTemplate(platform, parent)), platform })
    } catch (e) {
      setError(errorMessage(e))
    }
  }

  const runPreview = async () => {
    setBusy(true)
    setError(null)
    try {
      setPreview(await api.importPreview(platform, folder, needsSource ? sourceLocale.trim() : null))
    } catch (e) {
      setError(errorMessage(e))
    } finally {
      setBusy(false)
    }
  }

  const apply = async () => {
    setBusy(true)
    setError(null)
    try {
      setApplied(await api.importApply())
    } catch (e) {
      setError(errorMessage(e))
    } finally {
      setBusy(false)
    }
  }

  if (applied !== null) {
    return (
      <>
        <DialogBody>
          <div className="flex items-start gap-2">
            <CheckCircle2 className="mt-0.5 size-4 text-st-reviewed" />
            <div>
              <p className="font-medium">Import finished</p>
              <p className="text-muted-foreground">
                {applied.toLocaleString()} change{applied === 1 ? '' : 's'} applied as one step. Use Undo to revert it.
              </p>
            </div>
          </div>
        </DialogBody>
        <DialogFooter>
          <Button onClick={() => onOpenChange(false)}>Done</Button>
        </DialogFooter>
      </>
    )
  }

  if (preview) {
    const sum = (k: 'new_keys' | 'new_values' | 'changed_values' | 'unchanged_values') =>
      preview.namespaces.reduce((n, x) => n + x[k], 0)
    const nothing = sum('new_keys') + sum('new_values') + sum('changed_values') === 0 && preview.new_locales.length === 0
    return (
      <>
        <DialogBody>
          <p className="text-muted-foreground">
            {preview.files} file{preview.files === 1 ? '' : 's'} read from {PLATFORM_LABEL[preview.platform]} · source locale{' '}
            <span className="font-mono text-foreground">{preview.source_locale}</span>
          </p>
          {preview.new_locales.length > 0 && (
            <p>
              New locales: <span className="font-mono">{preview.new_locales.join(', ')}</span>
            </p>
          )}
          <div className="overflow-auto rounded border">
            <table className="w-full text-[12.5px]">
              <thead className="bg-panel text-left text-xs text-muted-foreground">
                <tr>
                  <th className="px-2 py-1.5 font-medium">Namespace</th>
                  <th className="px-2 py-1.5 font-medium">File</th>
                  <th className="px-2 py-1.5 text-right font-medium">New keys</th>
                  <th className="px-2 py-1.5 text-right font-medium">New values</th>
                  <th className="px-2 py-1.5 text-right font-medium">Changed</th>
                  <th className="px-2 py-1.5 text-right font-medium">Unchanged</th>
                </tr>
              </thead>
              <tbody className="tabular-nums">
                {preview.namespaces.map((n) => (
                  <tr key={n.file + n.namespace} className="border-t">
                    <td className="px-2 py-1">
                      {n.namespace}
                      {n.new_namespace && <span className="ml-1 text-[11px] text-st-reviewed">new</span>}
                    </td>
                    <td className="selectable max-w-56 truncate px-2 py-1 font-mono text-[11.5px] text-muted-foreground" title={n.file}>
                      {n.file}
                    </td>
                    <td className="px-2 py-1 text-right">{n.new_keys}</td>
                    <td className="px-2 py-1 text-right">{n.new_values}</td>
                    <td className="px-2 py-1 text-right">{n.changed_values}</td>
                    <td className="px-2 py-1 text-right text-muted-foreground">{n.unchanged_values}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <Warnings warnings={preview.warnings} />
          {nothing && <p className="text-muted-foreground">Everything is already up to date. There is nothing to import.</p>}
          {error && <ErrorText>{error}</ErrorText>}
        </DialogBody>
        <DialogFooter>
          <Button variant="ghost" className="mr-auto" onClick={() => setPreview(null)} disabled={busy}>
            Back
          </Button>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button onClick={apply} disabled={busy || nothing}>
            {busy ? 'Applying…' : 'Apply import'}
          </Button>
        </DialogFooter>
      </>
    )
  }

  return (
    <form
      className="contents"
      onSubmit={(e) => {
        e.preventDefault()
        runPreview()
      }}
    >
      <DialogBody>
        <Field label="Platform" htmlFor="imp-platform">
          <NativeSelect id="imp-platform" value={platform} onChange={(e) => setPlatform(e.target.value as Platform)}>
            {PLATFORMS.map((p) => (
              <option key={p} value={p}>
                {PLATFORM_LABEL[p]}
              </option>
            ))}
          </NativeSelect>
        </Field>
        <Field label={isFile ? 'File' : 'Folder'} htmlFor="imp-folder" hint={PLATFORM_FOLDER_HINT[platform]}>
          <div className="flex gap-2">
            <Input
              id="imp-folder"
              value={folder}
              onChange={(e) => setFolders((f) => ({ ...f, [platform]: e.target.value }))}
              placeholder={isFile ? '/path/to/strings.xlsx' : '/path/to/folder'}
              className="font-mono text-[12px]"
            />
            <Button variant="outline" onClick={browse}>
              {isFile ? <FileSpreadsheet /> : <FolderOpen />} Browse…
            </Button>
          </div>
        </Field>
        <TemplateHint
          platform={platform}
          template={template?.platform === platform ? template : null}
          onDownload={downloadTemplate}
          // The spreadsheet template holds strings.xlsx and strings.csv: import the Excel one.
          onUse={(f) => setFolders((x) => ({ ...x, [platform]: isFile ? `${f}/strings.xlsx` : f }))}
        />
        {needsSource && (
          <Field label="Source locale of these files" htmlFor="imp-src" hint="The language the strings were written in, for example en or pt-BR.">
            <Input id="imp-src" value={sourceLocale} onChange={(e) => setSourceLocale(e.target.value)} className="w-40 font-mono" />
          </Field>
        )}
        {error && <ErrorText>{error}</ErrorText>}
      </DialogBody>
      <DialogFooter>
        <Button variant="outline" onClick={() => onOpenChange(false)}>
          Cancel
        </Button>
        <Button type="submit" disabled={busy || !folder.trim()}>
          {busy ? 'Reading…' : 'Preview'}
        </Button>
      </DialogFooter>
    </form>
  )
}

function TemplateHint({
  platform,
  template,
  onDownload,
  onUse,
}: {
  platform: Platform
  template: TemplateResult | null
  onDownload: () => void
  onUse: (folder: string) => void
}) {
  if (!template) {
    return (
      <div className="flex items-center justify-between gap-3 rounded border border-dashed px-3 py-2 text-[12.5px]">
        <span className="text-muted-foreground">Not sure what the {PLATFORM_LABEL[platform]} files should look like?</span>
        <Button variant="outline" size="sm" onClick={onDownload}>
          <Download /> Download template
        </Button>
      </div>
    )
  }
  return (
    <div className="space-y-1.5 rounded border px-3 py-2 text-[12.5px]" role="status">
      <p className="flex items-center gap-1.5 font-medium">
        <CheckCircle2 className="size-4 text-st-reviewed" /> Template saved
      </p>
      <p className="selectable break-all font-mono text-[11.5px] text-muted-foreground">{template.folder}</p>
      <ul className="selectable list-inside list-disc font-mono text-[11.5px] text-muted-foreground">
        {template.files.map((f) => (
          <li key={f}>{f}</li>
        ))}
      </ul>
      <p className="text-muted-foreground">
        It shows a plain string, a placeholder, a plural and a string that is never translated. README.txt explains where these
        files go in your project.
      </p>
      <Button variant="outline" size="sm" onClick={() => onUse(template.folder)}>
        Try importing it
      </Button>
    </div>
  )
}
