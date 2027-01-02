const AGAIN = 15_000
const WRITE_EVERY = 250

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

// Writes along what the model writes, while a chat in shellrunner shows this session.
function follow($) {
  const blocks = []
  let file = ''
  let last = 0
  let writing = false
  const place = async () => {
    const [bus, pane] = await Promise.all([$.env.get('SHELLRUNNER_BUS'), $.env.get('SHELLRUNNER_PANE')])
    if (bus && pane) file = `${bus}/writing/${pane}`
  }
  place().catch(() => {})
  return async ({ index, text }) => {
    blocks[index] = (blocks[index] ?? '') + text
    const now = Date.now()
    if (!file || writing || now - last < WRITE_EVERY) return
    writing = true
    last = now
    try {
      if (await $.fs.exists(`${file}.on`)) await $.fs.write(file, JSON.stringify(blocks.filter(Boolean)))
    } finally {
      writing = false
    }
  }
}

export function register(on) {
  on('turn.step', async function* ($, e, next) {
    const write = e.agentId ? null : follow($)
    const stream = next(e)
    for await (const chunk of stream) {
      if (write && chunk.kind === 'text') write(chunk).catch(() => {})
      yield chunk
    }
    tell($).catch(() => {})
    return await stream.result
  })
}
