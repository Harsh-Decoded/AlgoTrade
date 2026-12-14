// The product's mark and name (brand/, decision 0022), in its places: the sidebar's head (with the version, the name
// hidden while the sidebar shows icons only), the top bar (while the sidebar is hidden) and the start-up check screen.
import mark from '@brand/mark.svg'
import { brand } from '@/lib/brand'
import { useAppState } from '@/lib/engine/app'

export function BrandMark({ className }: { className?: string }) {
  return <img src={mark} alt="" className={className} />
}

export function AppBrand({ place }: { place: 'sidebar' | 'bar' }) {
  const version = useAppState()?.version.version
  if (place === 'bar')
    return (
      <span className="flex shrink-0 items-center gap-2">
        <BrandMark className="size-6" />
        <span className="text-sm font-medium">{brand.product}</span>
      </span>
    )
  return (
    <div className="flex items-center gap-2 p-1 group-data-[collapsible=icon]:justify-center group-data-[collapsible=icon]:p-0">
      <BrandMark className="size-8 shrink-0" />
      <div className="grid min-w-0 leading-tight group-data-[collapsible=icon]:hidden">
        <span className="truncate text-sm font-medium">{brand.product}</span>
        {version && <span className="truncate text-xs text-muted-foreground">Version {version}</span>}
      </div>
    </div>
  )
}
