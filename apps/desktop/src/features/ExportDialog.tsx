import { useEffect, useState } from 'react'
import { CheckCircle2, FolderOpen } from 'lucide-react'
import type { ExportPreview_Serialize, ExportReport, ExportRequest, Platform, ProjectInfo_Serialize, SheetFormat } from '@/bindings'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox, Switch } from '@/components/ui/checkbox'
import { Dialog, DialogBody, DialogContent, DialogFooter } from '@/components/ui/dialog'
import { Input, Label, NativeSelect } from '@/components/ui/input'
import { api, pickFolder } from '@/lib/api'
import { PLATFORMS, PLATFORM_LABEL, cn, errorMessage } from '@/lib/utils'
import { ErrorText, Warnings } from './Feedback'

type Props = {
  open: boolean
  onOpenChange: (o: boolean) => void
  project: ProjectInfo_Serialize
  /** "Import first": close this dialog and open the import dialog for that platform and folder. */
  onImportFirst: (platform: Platform, folder: string) => void
}

export function ExportDialog(props: Props) {
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent title="Export" description="Write platform files for the platforms you tick. Nothing is exported automatically." wide>
        {props.open && <ExportFlow {...props} />}
      </DialogContent>
    </Dialog>
  )
}

const STATE_TONE = { new: 'reviewed', changed: 'outdated', unchanged: 'neutral' } as const

function ExportFlow({ project, onOpenChange, onImportFirst }: Props) {
  const [ready, setReady] = useState(false)
  const [selected, setSelected] = useState<Set<Platform>>(new Set())
  const [dest, setDest] = useState<Partial<Record<Platform, string>>>({})
  const [draft, setDraft] = useState<Partial<Record<Platform, boolean>>>({})
  const [locales, setLocales] = useState<Set<string>>(new Set(project.locales))
  const [jsonNested, setJsonNested] = useState(true)
  const [jsonIndent, setJsonIndent] = useState(2)
  const [sheetFormat, setSheetFormat] = useState<SheetFormat>('xlsx')
  const [preview, setPreview] = useState<ExportPreview_Serialize | null>(null)
  const [report, setReport] = useState<ExportReport | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  // Restore the last selection for this project; a new project has nothing ticked.
  useEffect(() => {
    api.exportPrefs().then(
      (p) => {
        setSelected(new Set(p.selected))
        setDest(p.destinations)
        setDraft(p.include_ai_draft)
        if (p.locales.length) setLocales(new Set(p.locales.filter((l) => project.locales.includes(l))))
        if (p.json_nested != null) setJsonNested(p.json_nested)
        if (p.json_indent != null) setJsonIndent(p.json_indent)
        if (p.sheet_format != null) setSheetFormat(p.sheet_format)
        setReady(true)
      },
      (e) => {
        setError(errorMessage(e))
        setReady(true)
      },
    )
    // Only on open.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const ticked = PLATFORMS.filter((p) => selected.has(p))
  const missingDest = ticked.filter((p) => !dest[p]?.trim())
  const allLocales = project.locales.every((l) => locales.has(l) || l === project.source_locale)

  const request = (): ExportRequest => ({
    platforms: ticked.map((p) => ({ platform: p, destination: dest[p]!.trim(), include_ai_draft: !!draft[p] })),
    locales: allLocales ? [] : project.locales.filter((l) => locales.has(l) || l === project.source_locale),
    json_nested: jsonNested,
    json_indent: jsonIndent,
    sheet_format: sheetFormat,
  })

  // The spreadsheet is imported from its file, not from the folder it was written to.
  const importFirst = (p: Platform, destination: string) =>
    onImportFirst(p, p === 'sheet' ? `${destination.replace(/[\\/]+$/, '')}/strings.${sheetFormat}` : destination)

  const jsonLike = (['json', 'web'] as const).filter((p) => selected.has(p))

  const run = async <T,>(f: () => Promise<T>, then: (v: T) => void) => {
    setBusy(true)
    setError(null)
    try {
      then(await f())
    } catch (e) {
      setError(errorMessage(e))
    } finally {
      setBusy(false)
    }
  }

  const toggle = (p: Platform, on: boolean) =>
    setSelected((s) => {
      const n = new Set(s)
      if (on) n.add(p)
      else n.delete(p)
      return n
    })

  if (report) {
    return (
      <>
        <DialogBody>
          <div className="flex items-start gap-2">
            <CheckCircle2 className="mt-0.5 size-4 text-st-reviewed" />
            <div>
              <p className="font-medium">Export finished</p>
              <p className="text-muted-foreground">
                {report.written} file{report.written === 1 ? '' : 's'} written, {report.unchanged} unchanged.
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
    const unknown = preview.platforms.filter((p) => p.unknown_keys.length > 0)
    return (
      <>
        <DialogBody>
          {unknown.length > 0 && (
            <section className="rounded border border-st-conflict/50 bg-st-conflict-bg/40 p-2.5" role="alert">
              <p className="font-medium text-st-conflict">Some destination files contain keys this project does not know.</p>
              <p className="mt-0.5 text-[12.5px] text-muted-foreground">
                Overwriting removes them from those files. Import them first to keep them.
              </p>
              {unknown.map((pp) => (
                <div key={pp.platform} className="mt-2">
                  <p className="text-[12.5px] font-medium">{PLATFORM_LABEL[pp.platform]}</p>
                  {pp.unknown_keys.map((u) => (
                    <p key={u.namespace} className="selectable text-[12px]">
                      <span className="text-muted-foreground">{u.namespace}: </span>
                      <span className="font-mono">{u.keys.join(', ')}</span>
                    </p>
                  ))}
                </div>
              ))}
            </section>
          )}
          {preview.platforms.map((pp) => {
            const counts = { new: 0, changed: 0, unchanged: 0 } as Record<string, number>
            pp.files.forEach((f) => (counts[f.state] = (counts[f.state] ?? 0) + 1))
            return (
              <section key={pp.platform} className="rounded border">
                <header className="flex flex-wrap items-center gap-2 border-b bg-panel px-2 py-1.5">
                  <h3 className="text-[13px] font-semibold">{PLATFORM_LABEL[pp.platform]}</h3>
                  <span className="selectable min-w-0 flex-1 truncate font-mono text-[11.5px] text-muted-foreground" title={pp.destination}>
                    {pp.destination}
                  </span>
                  <span className="text-[11.5px] text-muted-foreground">
                    {counts.new} new · {counts.changed} changed · {counts.unchanged} unchanged
                  </span>
                </header>
                <ul className="selectable max-h-40 overflow-auto text-[12px]">
                  {pp.files.map((f) => (
                    <li key={f.path} className="flex items-center gap-2 border-b px-2 py-0.5 last:border-b-0">
                      <Badge tone={STATE_TONE[f.state as keyof typeof STATE_TONE] ?? 'neutral'} className="w-16 justify-center">
                        {f.state}
                      </Badge>
                      <span className={cn('truncate font-mono text-[11.5px]', f.state === 'unchanged' && 'text-muted-foreground')}>{f.path}</span>
                    </li>
                  ))}
                  {pp.files.length === 0 && <li className="px-2 py-1 text-muted-foreground">No files.</li>}
                </ul>
                {pp.warnings.length > 0 && (
                  <div className="border-t p-2">
                    <Warnings warnings={pp.warnings} />
                  </div>
                )}
              </section>
            )
          })}
          {error && <ErrorText>{error}</ErrorText>}
        </DialogBody>
        <DialogFooter>
          {unknown.length > 0 ? (
            <>
              <Button variant="outline" onClick={() => onOpenChange(false)}>
                Cancel
              </Button>
              <Button variant="destructive" disabled={busy} onClick={() => run(() => api.exportApply(request(), true), setReport)}>
                Overwrite
              </Button>
              <Button onClick={() => importFirst(unknown[0].platform, unknown[0].destination)}>Import first</Button>
            </>
          ) : (
            <>
              <Button variant="ghost" className="mr-auto" onClick={() => setPreview(null)} disabled={busy}>
                Back
              </Button>
              <Button variant="outline" onClick={() => onOpenChange(false)}>
                Cancel
              </Button>
              <Button disabled={busy} onClick={() => run(() => api.exportApply(request(), false), setReport)}>
                {busy ? 'Exporting…' : 'Export'}
              </Button>
            </>
          )}
        </DialogFooter>
      </>
    )
  }

  return (
    <>
      <DialogBody aria-busy={!ready}>
        <fieldset className="flex flex-col gap-1.5" disabled={!ready}>
          <legend className="mb-1 text-xs font-medium text-muted-foreground">Platforms</legend>
          {PLATFORMS.map((p) => {
            const on = selected.has(p)
            return (
              <div key={p} className={cn('rounded border px-2.5 py-2', on && 'border-primary/50 bg-panel')}>
                <div className="flex items-center gap-2">
                  <Checkbox id={`exp-${p}`} checked={on} onCheckedChange={(v) => toggle(p, v === true)} />
                  <label htmlFor={`exp-${p}`} className="text-[13px] font-medium">
                    {PLATFORM_LABEL[p]}
                  </label>
                </div>
                {on && (
                  <div className="mt-2 flex flex-col gap-2 pl-6">
                    <div className="flex items-center gap-2">
                      <Label htmlFor={`exp-dest-${p}`} className="w-20 shrink-0">
                        Destination
                      </Label>
                      <Input
                        id={`exp-dest-${p}`}
                        value={dest[p] ?? ''}
                        placeholder="Choose a folder"
                        aria-invalid={!dest[p]?.trim()}
                        onChange={(e) => setDest((d) => ({ ...d, [p]: e.target.value }))}
                        className="font-mono text-[12px]"
                      />
                      <Button
                        variant="outline"
                        onClick={async () => {
                          const f = await pickFolder(`Export ${PLATFORM_LABEL[p]} to`, dest[p])
                          if (f) setDest((d) => ({ ...d, [p]: f }))
                        }}
                      >
                        <FolderOpen /> Browse…
                      </Button>
                    </div>
                    <div className="flex items-center gap-2">
                      <Switch id={`exp-draft-${p}`} checked={!!draft[p]} onCheckedChange={(v) => setDraft((d) => ({ ...d, [p]: v }))} />
                      <label htmlFor={`exp-draft-${p}`} className="text-[12.5px]">
                        Include AI drafts
                      </label>
                    </div>
                    {p === 'sheet' && (
                      <div className="flex items-center gap-2">
                        <Label htmlFor="exp-sheet-format" className="w-20 shrink-0">
                          File type
                        </Label>
                        <NativeSelect
                          id="exp-sheet-format"
                          className="w-56"
                          value={sheetFormat}
                          onChange={(e) => setSheetFormat(e.target.value as SheetFormat)}
                        >
                          <option value="xlsx">Excel (strings.xlsx)</option>
                          <option value="csv">CSV, UTF-8 (strings.csv)</option>
                        </NativeSelect>
                      </div>
                    )}
                  </div>
                )}
              </div>
            )
          })}
        </fieldset>

        <fieldset className="flex flex-col gap-1" disabled={!ready}>
          <legend className="mb-1 text-xs font-medium text-muted-foreground">Locales</legend>
          <div className="flex flex-wrap gap-x-4 gap-y-1.5">
            {project.locales.map((l) => {
              const isSrc = l === project.source_locale
              return (
                <div key={l} className="flex items-center gap-1.5">
                  <Checkbox
                    id={`exp-loc-${l}`}
                    checked={isSrc || locales.has(l)}
                    disabled={isSrc}
                    onCheckedChange={(v) =>
                      setLocales((s) => {
                        const n = new Set(s)
                        if (v === true) n.add(l)
                        else n.delete(l)
                        return n
                      })
                    }
                  />
                  <label htmlFor={`exp-loc-${l}`} className="font-mono text-[12.5px]">
                    {l}
                    {isSrc && <span className="ml-1 font-sans text-[11px] text-muted-foreground">(source, always)</span>}
                  </label>
                </div>
              )
            })}
          </div>
        </fieldset>

        {jsonLike.length > 0 && (
          <fieldset className="flex flex-wrap items-center gap-4" disabled={!ready}>
            <legend className="mb-1 text-xs font-medium text-muted-foreground">
              {jsonLike.map((p) => PLATFORM_LABEL[p]).join(' and ')} options
            </legend>
            <div className="flex items-center gap-2">
              <Label htmlFor="exp-json-shape">Shape</Label>
              <NativeSelect id="exp-json-shape" className="w-56" value={jsonNested ? 'nested' : 'flat'} onChange={(e) => setJsonNested(e.target.value === 'nested')}>
                <option value="nested">Nested (split names on “.”)</option>
                <option value="flat">Flat</option>
              </NativeSelect>
            </div>
            <div className="flex items-center gap-2">
              <Label htmlFor="exp-json-indent">Indent</Label>
              <NativeSelect id="exp-json-indent" className="w-40" value={jsonIndent} onChange={(e) => setJsonIndent(Number(e.target.value))}>
                <option value={2}>2 spaces</option>
                <option value={4}>4 spaces</option>
                <option value={0}>None (minified)</option>
              </NativeSelect>
            </div>
          </fieldset>
        )}
        {error && <ErrorText>{error}</ErrorText>}
      </DialogBody>
      <DialogFooter>
        {ticked.length === 0 ? (
          <span className="mr-auto text-xs text-muted-foreground">Tick at least one platform.</span>
        ) : (
          missingDest.length > 0 && (
            <span className="mr-auto text-xs text-muted-foreground">Choose a destination folder for {missingDest.map((p) => PLATFORM_LABEL[p]).join(', ')}.</span>
          )
        )}
        <Button variant="outline" onClick={() => onOpenChange(false)}>
          Cancel
        </Button>
        <Button disabled={!ready || busy || ticked.length === 0 || missingDest.length > 0} onClick={() => run(() => api.exportPreview(request()), setPreview)}>
          {busy ? 'Checking…' : 'Preview'}
        </Button>
      </DialogFooter>
    </>
  )
}
