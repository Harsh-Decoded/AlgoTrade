// "About this copy" as a dialog while the status bar (and its (i) popover) is hidden; the details are in
// components/app/about.tsx.
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { ABOUT_NOTE, AboutDetails } from '@/components/app/about'
import { shell, useShell } from '@/lib/shellState'

/** About while the status bar (and its popover) is hidden. */
export function AboutDialog() {
  const { overlay } = useShell()
  return (
    <Dialog open={overlay === 'about'} onOpenChange={(o) => (o ? shell.open('about') : shell.close())}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>About this copy</DialogTitle>
          <DialogDescription>{ABOUT_NOTE}</DialogDescription>
        </DialogHeader>
        <AboutDetails />
      </DialogContent>
    </Dialog>
  )
}
