// Page list, in five groups (lib/nav.ts), as PrimeRMS ui-new. Three modes (lib/prefs.ts useSidebarMode): a rail of the
// group icons, the full list with the brand and folding group headings, or hidden. The button at the foot switches
// rail and full list; Ctrl B or the button at the top left of the top bar shows and hides it.
// Rail: each group as its icon in a pill with the name under it, in the middle or at the top of the rail (Appearance);
// a group opens its pages beside the rail on click (never on hover). A page not built yet is listed, disabled, with
// "Not built yet" on hover and keyboard focus. Up / Down / Home / End / a letter move inside a list (useRovingList).
import { useRef, useState } from 'react'
import { ChevronDownIcon, PanelLeftCloseIcon, PanelLeftOpenIcon } from 'lucide-react'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuItem,
  useSidebar,
} from '@/components/ui/sidebar'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { AppBrand } from '@/components/app/brand'
import { NavGroupButton, NavMenuButton } from '@/components/app/nav'
import { useFoldedGroups, useRailAlign, useSidebarMode } from '@/lib/prefs'
import { workspace } from '@/workspace/controller'
import { isBuilt, NUMBERED, pagesByGroup, type PageDef, type PageGroup } from '@/workspace/pages'
import { useRovingList } from './useRovingList'

const shortcutOf = (path: string) => {
  const n = NUMBERED.indexOf(path)
  return n >= 0 ? `Control+${n + 1}` : undefined
}

/** One page of a list (full list, rail group); `onOpened` closes the list it sits in. */
function PageItem({ p, active, onOpened }: { p: PageDef; active: boolean; onOpened?: () => void }) {
  if (!isBuilt(p))
    return (
      <SidebarMenuItem>
        {/* the button is aria-disabled (no pointer events), so the hover tooltip sits on this wrapper; focus still
            reaches the button (its name says "not built yet") and bubbles to the wrapper, which shows the tooltip */}
        <Tooltip>
          <TooltipTrigger render={<div />}>
            <NavMenuButton aria-disabled="true" aria-label={`${p.label}, not built yet`}>
              <p.icon />
              <span>{p.label}</span>
            </NavMenuButton>
          </TooltipTrigger>
          <TooltipContent side="right">Not built yet</TooltipContent>
        </Tooltip>
      </SidebarMenuItem>
    )
  return (
    <SidebarMenuItem>
      <NavMenuButton
        isActive={active}
        aria-current={active ? 'page' : undefined}
        aria-keyshortcuts={shortcutOf(p.path)}
        onClick={() => {
          workspace.open(p.path)
          onOpened?.()
        }}
      >
        <p.icon />
        <span>{p.label}</span>
      </NavMenuButton>
    </SidebarMenuItem>
  )
}

/** The pages of one group as a menu list with arrow keys. */
function GroupPages({ group, active, onOpened }: { group: PageGroup; active: string; onOpened?: () => void }) {
  const ref = useRef<HTMLUListElement>(null)
  const onKey = useRovingList(ref)
  return (
    <SidebarMenu ref={ref} onKeyDownCapture={onKey} aria-label={group.label}>
      {group.pages.map((p) => (
        <PageItem key={p.path} p={p} active={active === p.path} onOpened={onOpened} />
      ))}
    </SidebarMenu>
  )
}

/** Rail: one icon per group, its pages beside the rail on click. */
function RailGroup({ group, active }: { group: PageGroup; active: string }) {
  const [open, setOpen] = useState(false)
  const here = group.pages.some((p) => p.path === active)
  return (
    <SidebarMenuItem>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger render={<NavGroupButton icon={group.icon} label={group.label} active={here} aria-label={group.label} />} />
        <PopoverContent side="right" align="start" className="w-56 gap-1 p-1">
          <PopoverTitle className="px-2 pt-1 text-xs text-muted-foreground">{group.label}</PopoverTitle>
          <GroupPages group={group} active={active} onOpened={() => setOpen(false)} />
        </PopoverContent>
      </Popover>
    </SidebarMenuItem>
  )
}

function Rail({ groups, active }: { groups: PageGroup[]; active: string }) {
  const ref = useRef<HTMLUListElement>(null)
  const onKey = useRovingList(ref)
  const [align] = useRailAlign()
  return (
    <SidebarContent>
      {/* my-auto centres the list but falls back to the top when the rail is too short for it */}
      <SidebarGroup className={align === 'center' ? 'my-auto px-0' : 'px-0'}>
        <SidebarMenu ref={ref} onKeyDownCapture={onKey} aria-label="Page groups" className="gap-3.5">
          {groups.map((g) => (
            <RailGroup key={g.id} group={g} active={active} />
          ))}
        </SidebarMenu>
      </SidebarGroup>
    </SidebarContent>
  )
}

function FullList({ groups, active }: { groups: PageGroup[]; active: string }) {
  const [folded, setFolded] = useFoldedGroups()
  return (
    <SidebarContent>
      {groups.map((g) => (
        <Collapsible
          key={g.id}
          open={!folded.includes(g.id)}
          onOpenChange={(o) => setFolded(o ? folded.filter((x) => x !== g.id) : [...folded, g.id])}
          className="group/collapsible"
        >
          <SidebarGroup className="py-1">
            <SidebarGroupLabel render={<CollapsibleTrigger />}>
              {g.label}
              <ChevronDownIcon className="ml-auto transition-transform group-data-[closed]/collapsible:-rotate-90" />
            </SidebarGroupLabel>
            <CollapsibleContent>
              <SidebarGroupContent>
                <GroupPages group={g} active={active} />
              </SidebarGroupContent>
            </CollapsibleContent>
          </SidebarGroup>
        </Collapsible>
      ))}
    </SidebarContent>
  )
}

export function PageSidebar({ pages, active }: { pages: PageDef[]; active: string }) {
  const groups = pagesByGroup(pages)
  const { state } = useSidebar()
  const { shown, toggleFull } = useSidebarMode()
  const rail = state === 'collapsed'
  const footLabel = rail ? 'Show page names' : 'Show icons only'
  return (
    <Sidebar data-region="sidebar" variant="inset" collapsible={shown ? 'icon' : 'offcanvas'} aria-label="Pages">
      <SidebarHeader>
        <AppBrand place="sidebar" />
      </SidebarHeader>
      {rail ? <Rail groups={groups} active={active} /> : <FullList groups={groups} active={active} />}
      <SidebarFooter>
        <SidebarMenu>
          <SidebarMenuItem>
            <NavMenuButton tooltip={footLabel} onClick={toggleFull} className="group-data-[collapsible=icon]:mx-auto">
              {rail ? <PanelLeftOpenIcon /> : <PanelLeftCloseIcon />}
              <span>{footLabel}</span>
            </NavMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarFooter>
    </Sidebar>
  )
}
