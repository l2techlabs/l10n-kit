import type { ProjectInfo_Serialize } from '@/bindings'
import { Dialog, DialogContent } from '@/components/ui/dialog'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { AiProviders } from './settings/AiProviders'
import { General } from './settings/General'
import { Glossary } from './settings/Glossary'
import { ProjectSettings } from './settings/ProjectSettings'

export type SettingsTab = 'ai' | 'project' | 'glossary' | 'general'

export function SettingsDialog(props: {
  open: boolean
  onOpenChange: (o: boolean) => void
  tab?: SettingsTab
  project: ProjectInfo_Serialize | null
  author: string | null
  version: string
  onAuthorChanged: (name: string) => void
}) {
  const { project } = props
  // Content unmounts while closed, so each opening starts on the requested tab with fresh data.
  let initial = props.tab ?? 'ai'
  if (!project && (initial === 'project' || initial === 'glossary')) initial = 'ai'
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent title="Settings" wide className="h-[min(88vh,620px)]">
        <Tabs defaultValue={initial} className="flex min-h-0 flex-1 flex-col">
          <TabsList aria-label="Settings sections">
            <TabsTrigger value="ai">AI providers</TabsTrigger>
            {project && <TabsTrigger value="project">Project</TabsTrigger>}
            {project && <TabsTrigger value="glossary">Glossary</TabsTrigger>}
            <TabsTrigger value="general">General</TabsTrigger>
          </TabsList>
          <TabsContent value="ai">
            <AiProviders />
          </TabsContent>
          {project && (
            <TabsContent value="project">
              <ProjectSettings project={project} />
            </TabsContent>
          )}
          {project && (
            <TabsContent value="glossary">
              <Glossary project={project} />
            </TabsContent>
          )}
          <TabsContent value="general">
            <General author={props.author} version={props.version} onAuthorChanged={props.onAuthorChanged} />
          </TabsContent>
        </Tabs>
      </DialogContent>
    </Dialog>
  )
}
