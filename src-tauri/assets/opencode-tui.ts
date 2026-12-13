import { mkdirSync, renameSync, writeFileSync } from "node:fs"
import { join } from "node:path"

export default {
  id: "shellrunner",
  setup(context: any) {
    const pane = process.env.SHELLRUNNER_PANE
    const bus = process.env.SHELLRUNNER_BUS
    if (!process.env.SHELLRUNNER_OPENCODE || !pane || !bus) return

    const data = context.data.session
    const shown: string[] = []
    let last = ""

    const write = (state: object) => {
      const dir = join(bus, "panes")
      mkdirSync(dir, { recursive: true })
      const file = join(dir, `${pane}.json`)
      writeFileSync(`${file}.tmp`, JSON.stringify({ pane, kind: "opencode", pid: process.pid, at: Date.now() / 1000, ...state }))
      renameSync(`${file}.tmp`, file)
    }

    /** Sessions left for another one or for home keep counting while they run. */
    const report = () => {
      try {
        const route = context.ui.router.current()
        const current: string | undefined = route.type === "session" ? data.root(route.sessionID) : undefined
        if (current && shown.at(-1) !== current) {
          if (shown.includes(current)) shown.splice(shown.indexOf(current), 1)
          shown.push(current)
        }
        const family: string[] = shown.flatMap((id) => data.family(id))
        const asking = family.some((id) => data.permission.list(id)?.length || data.form.list(id)?.length)
        const running = family.some((id) => data.status(id) === "running")
        const session = current ?? shown.at(-1)
        const info = session ? data.get(session) : undefined
        const state = {
          session_id: session ?? null,
          cwd: info?.location?.directory ?? process.cwd(),
          last_prompt: info?.title?.slice(0, 300) ?? null,
          status: asking ? "asking" : running ? "working" : "idle",
        }
        const next = JSON.stringify(state)
        if (next === last) return
        write(state)
        last = next
      } catch {}
    }

    report()
    const timer = setInterval(report, 500)
    return () => clearInterval(timer)
  },
}
