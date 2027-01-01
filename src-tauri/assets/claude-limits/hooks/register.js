const AGAIN = 15_000

let told = ''
let toldAt = 0
let telling = false

async function tell($) {
  const { rateLimits } = await $.session.usage()
  const limits = JSON.stringify(rateLimits)
  const now = Date.now()
  if (telling || !rateLimits.length || (limits === told && now - toldAt < AGAIN)) return
  telling = true
  try {
    const helper = await $.env.get('SHELLRUNNER_HELPER')
    if (!helper) return
    await $.process.run([helper, 'agent', 'claude-limits'], { stdin: limits, timeoutMs: 10_000 })
    told = limits
    toldAt = now
  } finally {
    telling = false
  }
}

export function register(on) {
  on('turn.step', async function* ($, e, next) {
    const result = yield* next(e)
    tell($).catch(() => {})
    return result
  })
}
