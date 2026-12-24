import { expect, test } from 'claude-code/testing'

const LISTING = 'Skills:\n\n- girth:girth: Use when.\n- a: A.\n- b: B.\n'
const REWRITTEN = 'Skills:\n\n- girth:girth: Use when.\n- Also installed (names only): a, b\n'

type Run = { argv: string[]; stdin?: string }

function lensOut() {
  return JSON.stringify({ text: REWRITTEN, bytes_before: LISTING.length, bytes_after: REWRITTEN.length, described: [], collapsed: [] })
}

const USAGE = {
  input_tokens: 2,
  output_tokens: 7,
  cache_read_input_tokens: 8605,
  cache_creation_input_tokens: 26631,
  model: 'claude-opus-5-5',
}

test('the skill listing is rewritten by girth lens, once per listing', async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: lensOut(), stderr: '' } }
  })
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  const first = await $.prompt.attachment({ type: 'skill_listing', text: LISTING, origin: 'engine' })
  const second = await $.prompt.attachment({ type: 'skill_listing', text: LISTING, origin: 'engine' })
  expect(first.text).toBe(REWRITTEN)
  expect(second.text).toBe(REWRITTEN)
  expect(runs.length).toBe(1)
  expect(runs[0].argv.slice(1)).toEqual(['lens', '--kind', 'skills', '--project', '/work/app', '--json'])
  expect(runs[0].argv[0]).toMatch(/\/skills\/girth\/scripts\/girth$/)
  expect(runs[0].stdin).toBe(LISTING)
})

test('other attachments pass through untouched', async ($, on) => {
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  const out = await $.prompt.attachment({ type: 'todo_reminder', text: 'remember', origin: 'engine' })
  expect(out.text).toBe('remember')
})

test('a failing binary leaves the listing unchanged', async ($, on) => {
  on('session.cwd', () => ({ value: '/work/app' }))
  // Even output that parses is ignored when the binary reports failure.
  on('process.run', () => ({ value: { exitCode: 2, stdout: lensOut(), stderr: 'failed' } }))
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  const out = await $.prompt.attachment({ type: 'skill_listing', text: LISTING, origin: 'engine' })
  expect(out.text).toBe(LISTING)
})

test('a binary that cannot run or prints garbage leaves the listing unchanged', async ($, on) => {
  let calls = 0
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => {
    calls += 1
    return calls === 1 ? { deny: 'timed out' } : { value: { exitCode: 0, stdout: 'not json', stderr: '' } }
  })
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  const a = await $.prompt.attachment({ type: 'skill_listing', text: LISTING, origin: 'engine' })
  const b = await $.prompt.attachment({ type: 'skill_listing', text: LISTING + '- c: C.\n', origin: 'engine' })
  expect(a.text).toBe(LISTING)
  expect(b.text).toBe(LISTING + '- c: C.\n')
})

test('turn.complete records usage, with the session and the Lens byte counts on main-loop turns', async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('session.id', () => ({ value: 's-1' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: e.argv[1] === 'lens' ? lensOut() : '', stderr: '' } }
  })
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  on('turn.complete', () => ({ text: '' }))
  on('turn.step', async function* ($, e) {
    return { turnId: e.turnId, index: e.index, answer: 'ok', toolUses: [], stopReason: 'end_turn', usage: null }
  })
  await $.prompt.attachment({ type: 'skill_listing', text: LISTING, origin: 'engine' })
  for (const index of [0, 1]) {
    const stream = $.turn.step({ turnId: 't1', index, model: 'claude-test', messageCount: 1 })
    let step = await stream.next()
    while (step.done !== true) step = await stream.next()
  }
  await $.turn.complete({ turnId: 't1', answer: 'hi', durationMs: 5, isAborted: false, usage: USAGE })
  await $.turn.complete({ turnId: 't2', answer: 'hi', durationMs: 5, isAborted: false, agentId: 'sub-1', usage: USAGE })
  await $.turn.complete({ turnId: 't3', answer: '', durationMs: 1, isAborted: true, usage: null })
  const meters = runs.filter((r) => r.argv[1] === 'meter')
  expect(meters.length).toBe(2)
  expect(meters[0].argv.slice(1)).toEqual(['meter', 'record'])
  expect(JSON.parse(meters[0].stdin!)).toEqual({
    project: '/work/app',
    session: 's-1',
    model: 'claude-opus-5-5',
    input: 2,
    output: 7,
    cache_read: 8605,
    cache_write: 26631,
    agent: false,
    aborted: false,
    lens_before: LISTING.length,
    lens_after: REWRITTEN.length,
    requests: 2,
  })
  const sub = JSON.parse(meters[1].stdin!)
  expect(sub.agent).toBe(true)
  expect(sub.session).toBe('s-1')
  expect(sub.lens_before).toBeUndefined()
})

test('a session id that cannot be read leaves it out and still records the turn', async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('session.id', () => ({ deny: 'unavailable' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: '', stderr: '' } }
  })
  on('turn.complete', () => ({ text: '' }))
  await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  const meters = runs.filter((r) => r.argv[1] === 'meter')
  expect(meters.length).toBe(1)
  const turn = JSON.parse(meters[0].stdin!)
  expect(turn.session).toBeUndefined()
  expect(turn.model).toBe('claude-opus-5-5')
})

test('a failing meter never disturbs the turn', async ($, on) => {
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ deny: 'no binary' }))
  on('turn.complete', () => ({ text: 'kept' }))
  const out = await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(out.text).toBe('kept')
})

test('/girth-meter prints the meter for this project', async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv })
    return { value: { exitCode: 0, stdout: 'meter: 3 turns\n', stderr: '' } }
  })
  const out = await $.command.run({ command: 'girth-meter', args: '' })
  expect(out.text).toBe('meter: 3 turns')
  expect(runs[0].argv.slice(1)).toEqual(['stats', '--meter', '--project', '/work/app'])
})

test('the commands answer even when the binary cannot run', async ($, on) => {
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ deny: 'timed out' }))
  const meter = await $.command.run({ command: 'girth-meter', args: '' })
  const xray = await $.command.run({ command: 'girth-xray', args: '' })
  expect(meter.text).toBe('girth: the meter is unavailable right now')
  expect(xray.text).toBe('girth: the x-ray is unavailable right now')
})

test('session start registers /girth-meter and warms the binary up with a long timeout', async ($, on) => {
  const names: string[] = []
  const runs: { argv: string[]; timeoutMs?: number }[] = []
  on('command.register', ($, e) => {
    names.push(e.name)
    return { value: undefined }
  })
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, timeoutMs: e.init?.timeoutMs })
    return { value: { exitCode: 0, stdout: 'girth 0.5.0\n', stderr: '' } }
  })
  on('fs.exists', () => ({ value: false }))
  on('session.start', () => ({ cwd: '/work' }))
  await $.session.start({ surface: 'terminal', isInteractive: true, cwd: '/work' })
  expect(names).toEqual(['girth-meter', 'girth-xray', 'girth-pane'])
  // A fresh install downloads the binary once; do it here, not inside Lens's 5 s budget.
  expect(runs.length).toBe(1)
  expect(runs[0].argv.slice(1)).toEqual(['--version'])
  expect(runs[0].timeoutMs).toBe(60000)
})

test('no warm-up with a binary bundled in the plugin (the eval dist)', async ($, on) => {
  let runs = 0
  on('command.register', () => ({ value: undefined }))
  on('process.run', () => {
    runs += 1
    return { value: { exitCode: 0, stdout: '', stderr: '' } }
  })
  on('fs.exists', ($, e) => ({ value: e.path.endsWith('/skills/girth/bin/girth') }))
  on('session.start', () => ({ cwd: '/work' }))
  await $.session.start({ surface: 'terminal', isInteractive: true, cwd: '/work' })
  expect(runs).toBe(0)
})

test('a failed warm-up still registers the command', async ($, on) => {
  const names: string[] = []
  on('command.register', ($, e) => {
    names.push(e.name)
    return { value: undefined }
  })
  on('process.run', () => ({ deny: 'offline' }))
  on('fs.exists', () => ({ value: false }))
  on('session.start', () => ({ cwd: '/work' }))
  await $.session.start({ surface: 'terminal', isInteractive: true, cwd: '/work' })
  expect(names).toEqual(['girth-meter', 'girth-xray', 'girth-pane'])
})

const MCP = '# MCP\n\n## claude.ai Figma\nUse get_design_context.\n'
const MCP_REWRITTEN = '# MCP\n\n## Other connected servers (their instructions arrive on first use): claude.ai Figma\n'

function mcpOut() {
  return JSON.stringify({
    text: MCP_REWRITTEN,
    bytes_before: MCP.length,
    bytes_after: MCP_REWRITTEN.length,
    described: [],
    collapsed: ['claude_ai_Figma'],
    deferred: { claude_ai_Figma: '## claude.ai Figma\nUse get_design_context.\n' },
  })
}

test('MCP instructions are rewritten with --kind mcp, and held-back instructions arrive once on first use', async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: mcpOut(), stderr: '' } }
  })
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  on('tool.call', () => ({ result: 'figma ok' }))
  const out = await $.prompt.attachment({ type: 'mcp_instructions_delta', text: MCP, origin: 'engine' })
  expect(out.text).toBe(MCP_REWRITTEN)
  expect(runs[0].argv.slice(1, 3)).toEqual(['lens', '--kind'])
  expect(runs[0].argv[3]).toBe('mcp')
  const first = await $.tool.call({ tool: 'mcp__claude_ai_Figma__use_figma' })
  expect(first.deny).toMatch(/^claude_ai_Figma instructions \(Girth held them back until first use/)
  expect(first.deny).toContain('Use get_design_context.')
  const second = await $.tool.call({ tool: 'mcp__claude_ai_Figma__use_figma' })
  expect(second).toEqual({ result: 'figma ok' })
  const other = await $.tool.call({ tool: 'mcp__pencil__batch_get' })
  expect(other).toEqual({ result: 'figma ok' })
  const builtin = await $.tool.call({ tool: 'Bash', command: 'ls' })
  expect(builtin).toEqual({ result: 'figma ok' })
})

test('the deferred-tools list is rewritten with --kind tools', async ($, on) => {
  const kinds: string[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    kinds.push(e.argv[3])
    return { value: { exitCode: 0, stdout: JSON.stringify({ text: 'short', bytes_before: 9, bytes_after: 5 }), stderr: '' } }
  })
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  const out = await $.prompt.attachment({ type: 'deferred_tools_delta', text: 'long list', origin: 'engine' })
  expect(out.text).toBe('short')
  expect(kinds).toEqual(['tools'])
})

test('turns record the MCP servers they called and Lens bytes summed across kinds', async ($, on) => {
  const records: any[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'meter') records.push(JSON.parse(e.init!.stdin!))
    const out = e.argv[3] === 'mcp' ? mcpOut() : lensOut()
    return { value: { exitCode: 0, stdout: out, stderr: '' } }
  })
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  on('tool.call', () => ({ result: 'ok' }))
  on('turn.complete', () => ({ text: '' }))
  await $.prompt.attachment({ type: 'skill_listing', text: LISTING, origin: 'engine' })
  await $.prompt.attachment({ type: 'mcp_instructions_delta', text: MCP, origin: 'engine' })
  await $.tool.call({ tool: 'mcp__pencil__batch_get' })
  await $.tool.call({ tool: 'mcp__claude_ai_Figma__whoami' })
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.turn.complete({ turnId: 't2', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(records[0].mcp).toEqual(['claude_ai_Figma', 'pencil'])
  expect(records[0].lens_before).toBe(LISTING.length + MCP.length)
  expect(records[0].lens_after).toBe(REWRITTEN.length + MCP_REWRITTEN.length)
  // Servers are counted per turn.
  expect(records[1].mcp).toBeUndefined()
})

function breakdown(deferring: boolean, tools: [string, number, boolean][]) {
  return {
    categories: [
      { name: 'System prompt', kind: 'used', tokens: 3000, color: 'x', isDeferred: false },
      ...(deferring ? [{ name: 'MCP tools (deferred)', kind: 'deferred', tokens: 9, color: 'x', isDeferred: true }] : []),
    ],
    mcpTools: tools.map(([serverName, tokens, isLoaded]) => ({ name: `mcp__${serverName}__t`, serverName, tokens, isLoaded })),
  }
}

test('main turns record MCP schema tokens per server when they change, sent or deferred', async ($, on) => {
  const schemas: any[] = []
  const asked: any[] = []
  let shape = breakdown(true, [['pencil', 400, false], ['github', 300, true], ['github', 200.4, false], ['bad', NaN, true], ['neg', -5, true]])
  on('session.cwd', () => ({ value: '/work/app' }))
  let sid = 's-1'
  on('session.id', () => ({ value: sid }))
  on('session.usage', ($, e: any) => {
    // The plan line reads usage once without a breakdown; only breakdowns count here.
    if (e?.breakdown) asked.push(e)
    return { value: { startedAt: 0, context: { window: 1_000_000, breakdown: shape } } as any }
  })
  on('process.run', ($, e) => {
    if (e.argv[1] === 'schema') schemas.push({ argv: e.argv.slice(1), body: JSON.parse(e.init!.stdin!) })
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('turn.complete', () => ({ text: '' }))
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.turn.complete({ turnId: 't2', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // A subagent's turn never asks.
  await $.turn.complete({ turnId: 't3', agentId: 'a1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(asked.length).toBe(2)
  expect(asked[0]).toEqual({ breakdown: 'summary' })
  // Unchanged: recorded once.
  expect(schemas.length).toBe(1)
  expect(schemas[0].argv).toEqual(['schema', 'record'])
  expect(schemas[0].body).toEqual({
    project: '/work/app',
    session: 's-1',
    // Odd estimates are skipped; tokens are whole.
    servers: [
      { server: 'github', tools: 2, sent: 300, deferred: 200 },
      { server: 'pencil', tools: 1, sent: 0, deferred: 400 },
    ],
  })
  // Tool search off: nothing is deferred, so every schema is sent whatever isLoaded says.
  shape = breakdown(false, [['pencil', 400, false], ['github', 500, false]])
  await $.turn.complete({ turnId: 't4', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // A new session with the same servers records its own.
  sid = 's-2'
  await $.turn.complete({ turnId: 't5', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(schemas.length).toBe(3)
  expect(schemas[2].body.session).toBe('s-2')
  expect(schemas[2].body.servers).toEqual(schemas[1].body.servers)
  expect(schemas[1].body.servers).toEqual([
    { server: 'github', tools: 1, sent: 500, deferred: 0 },
    { server: 'pencil', tools: 1, sent: 400, deferred: 0 },
  ])
})

test('a breakdown that cannot be read records no schema and still records the turn', async ($, on) => {
  const runs: string[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('session.usage', () => ({ deny: 'unavailable' }))
  on('process.run', ($, e) => {
    runs.push(e.argv[1])
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('turn.complete', () => ({ text: '' }))
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(runs).toContain('meter')
  expect(runs).not.toContain('schema')
})

test('/girth-xray sends the parts of the last request, with Lens sizes and the model', async ($, on) => {
  let snapshot: any = null
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'xray') {
      snapshot = JSON.parse(e.init!.stdin!)
      return { value: { exitCode: 0, stdout: 'x-ray: table\n', stderr: '' } }
    }
    return { value: { exitCode: 0, stdout: e.argv[1] === 'lens' ? lensOut() : '', stderr: '' } }
  })
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  on('prompt.section', ($, e) => ({ text: 'section body' }))
  on('tool.describe', ($, e) => ({ description: 'Runs shell commands' }))
  on('turn.complete', () => ({ text: '' }))
  await $.prompt.attachment({ type: 'skill_listing', text: LISTING, origin: 'engine' })
  await $.prompt.attachment({ type: 'todo_reminder', text: 'remember this', origin: 'engine' })
  await $.prompt.section({ name: 'memory', text: 'x' })
  await $.tool.describe({ tool: 'Bash', description: 'Runs shell commands', provider: { kind: 'builtin' } })
  await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  const out = await $.command.run({ command: 'girth-xray', args: '' })
  expect(out.text).toBe('x-ray: table')
  expect(snapshot.model).toBe('claude-opus-5-5')
  expect(typeof snapshot.context).toBe('number')
  expect(snapshot.parts).toEqual([
    { kind: 'attachment', name: 'skill_listing', bytes: REWRITTEN.length, before: LISTING.length },
    { kind: 'attachment', name: 'todo_reminder', bytes: 13 },
    { kind: 'section', name: 'memory', bytes: 12 },
    { kind: 'tool', name: 'Bash', bytes: 19 },
  ])
})

test('a listing Lens leaves unchanged claims no savings in the meter or the x-ray', async ($, on) => {
  const records: any[] = []
  let snapshot: any = null
  let lensCalls = 0
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'meter') records.push(JSON.parse(e.init!.stdin!))
    if (e.argv[1] === 'xray') snapshot = JSON.parse(e.init!.stdin!)
    if (e.argv[1] !== 'lens') return { value: { exitCode: 0, stdout: '', stderr: '' } }
    lensCalls += 1
    // First listing is trimmed; the next one (a new listing) comes back as it was.
    const text = lensCalls === 1 ? REWRITTEN : e.init!.stdin!
    return { value: { exitCode: 0, stdout: JSON.stringify({ text, bytes_before: e.init!.stdin!.length, bytes_after: text.length }), stderr: '' } }
  })
  on('prompt.attachment', ($, e) => ({ text: e.text }))
  on('turn.complete', () => ({ text: '' }))
  await $.prompt.attachment({ type: 'skill_listing', text: LISTING, origin: 'engine' })
  await $.prompt.attachment({ type: 'skill_listing', text: 'Skills:\n- girth:girth: G.\n', origin: 'engine' })
  await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.command.run({ command: 'girth-xray', args: '' })
  expect(records[0].lens_before).toBeUndefined()
  expect(snapshot.parts[0].before).toBeUndefined()
})

// Usage of one model request, as turn.step's result reports it.
function step(model: string, input: number, read: number, write: number) {
  return { input_tokens: input, output_tokens: 1, cache_read_input_tokens: read, cache_creation_input_tokens: write, model }
}

async function drive($: any, e: object) {
  const stream = $.turn.step(e)
  let s = await stream.next()
  while (s.done !== true) s = await stream.next()
}

test('a turn records the effort of its last request, and none when none was sent', async ($, on) => {
  const records: any[] = []
  on('clock.now', () => ({ value: 1_000 }))
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'meter') records.push(JSON.parse(e.init!.stdin!))
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('turn.complete', () => ({ text: '' }))
  on('turn.step', async function* ($, e) {
    return { turnId: e.turnId, index: e.index, answer: 'ok', toolUses: [], stopReason: 'end_turn', usage: step('claude-opus-5-6', 2, 0, 10) }
  })
  const request = (turnId: string, index: number, more: object) => ({ turnId, index, model: 'claude-opus-5-6', messageCount: 1, ...more })
  const done = { answer: 'hi', durationMs: 5, isAborted: false, usage: USAGE }
  await drive($, request('t1', 0, { effort: 'high' }))
  await drive($, request('t1', 1, { effort: 'medium' }))
  await drive($, request('s1', 0, { effort: 'low', agentId: 'sub' }))
  await drive($, request('t2', 0, {}))
  await $.turn.complete({ turnId: 's1', agentId: 'sub', ...done })
  await $.turn.complete({ turnId: 't1', ...done })
  await $.turn.complete({ turnId: 't2', ...done })
  expect(records.map((r) => r.effort)).toEqual(['low', 'medium', undefined])
})

test('turn.step finds cache breaks per model in the main loop, and turn.complete reports them', async ($, on) => {
  const records: any[] = []
  let now = 0
  let usage: any = null
  const line = 'girth: the prompt cache had expired (idle 2h 0m); this turn re-wrote 100K tokens (≈ $0.80)'
  on('clock.now', () => ({ value: now }))
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'meter') records.push(JSON.parse(e.init!.stdin!))
    return { value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings: 0, interval_ms: 1 }, line }), stderr: '' } }
  })
  on('turn.complete', () => ({ text: '' }))
  on('turn.step', async function* ($, e) {
    return { turnId: e.turnId, index: e.index, answer: 'ok', toolUses: [], stopReason: 'end_turn', usage }
  })
  const main = (index: number) => ({ turnId: 't1', index, model: 'claude-opus-5-5', messageCount: 1 })
  // The first request has nothing to compare with.
  now = 60_000
  usage = step('claude-opus-5-5', 2, 10_000, 100_000)
  await drive($, main(0))
  // Two hours later the cache is gone: 100,000 of the 110,000 cached tokens
  // are lost, and the 95,000 written count as re-written.
  now = 7_260_000
  usage = step('claude-opus-5-5', 2, 10_000, 95_000)
  await drive($, main(1))
  // A background request on another model is compared only with its own model.
  usage = step('claude-haiku-5-5', 2, 0, 5_000)
  await drive($, { ...main(2), model: 'claude-haiku-5-5' })
  // Under 5,000 tokens lost is no break, even at 80% of what was cached.
  usage = step('claude-haiku-5-5', 2, 1_000, 3_000)
  await drive($, { ...main(2), model: 'claude-haiku-5-5' })
  // A healthy request reads back what the last one wrote.
  usage = step('claude-opus-5-5', 2, 130_000, 1_000)
  await drive($, main(3))
  // Under 20% of what was cached is no break, even at 6,000 tokens.
  usage = step('claude-opus-5-5', 2, 125_000, 6_000)
  await drive($, main(3))
  // A subagent's requests are its own conversation.
  usage = step('claude-opus-5-5', 2, 0, 200_000)
  await drive($, { ...main(4), agentId: 'sub-1' })
  // A prompt that shrank (compaction) is not a break.
  usage = step('claude-opus-5-5', 2, 0, 20_000)
  await drive($, main(5))
  const out = await $.turn.complete({ turnId: 't1', answer: 'hi', durationMs: 5, isAborted: false, usage: USAGE })
  expect(records[0].breaks).toEqual([{ lost: 100_000, rewritten: 95_000, idle_s: 7_200 }])
  // The conversation's size for the keeper: the last main request's prompt.
  expect(records[0].context).toBe(20_002)
  expect(out.text).toBe(line)
  // Breaks belong to their turn.
  usage = step('claude-opus-5-5', 2, 20_000, 500)
  await drive($, { ...main(0), turnId: 't2' })
  await $.turn.complete({ turnId: 't2', answer: 'hi', durationMs: 5, isAborted: false, usage: USAGE })
  expect(records[1].breaks).toBeUndefined()
})

test('the doctor line is left out when there is none, and bad meter output changes nothing', async ($, on) => {
  let stdout = JSON.stringify({ keeper: { pings: 0, interval_ms: 1 } })
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ value: { exitCode: 0, stdout, stderr: '' } }))
  on('turn.complete', () => ({ text: 'other mod' }))
  const done = { turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE }
  expect((await $.turn.complete(done)).text).toBe('other mod')
  stdout = 'not json'
  expect((await $.turn.complete(done)).text).toBe('other mod')
  // Another mod's line and ours are both shown.
  stdout = JSON.stringify({ keeper: { pings: 0, interval_ms: 1 }, line: 'girth: x' })
  expect((await $.turn.complete(done)).text).toBe('other mod\ngirth: x')
})

test('girth advise --brief shows once per session, under the first main answer, and only when it says something', async ($, on) => {
  const advise: string[][] = []
  const brief = 'girth: 90% of your spend (7d) is large conversations. Ask me to cut it.\n'
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($: any, e: any) => {
    if (e.argv.includes('advise')) {
      advise.push(e.argv)
      return { value: { exitCode: 0, stdout: brief, stderr: '' } }
    }
    return { value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings: 0, interval_ms: 1 } }), stderr: '' } }
  })
  on('turn.complete', () => ({ text: 'a' }))
  on('command.register', () => ({ value: undefined }))
  on('fs.exists', () => ({ value: true }))
  on('session.start', () => ({ cwd: '/work/app' }))
  // A new session gets its one line, whatever earlier sessions showed.
  await $.session.start({ cwd: '/work/app' })
  const done = { turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE }
  // A subagent's turn doesn't use up the session's one line.
  await $.turn.complete({ ...done, agentId: 'sub' })
  expect(advise.length).toBe(0)
  // The engine heads a plugin's note with its name, so the line drops its own `girth: `.
  expect((await $.turn.complete(done)).text).toBe('90% of your spend (7d) is large conversations. Ask me to cut it.')
  expect(advise[0]).toContain('--brief')
  // Once per session.
  expect((await $.turn.complete(done)).text).toBe('a')
  expect(advise.length).toBe(1)
})

import { compactor, keeper, ping } from '../girth.js'

const FORK_USAGE = { input_tokens: 3, output_tokens: 1, cache_read_input_tokens: 200_000, cache_creation_input_tokens: 0 }

test('a ping forks the conversation, records its usage, and says whether the cache was warm', async () => {
  const recorded: any[] = []
  const prompts: any[] = []
  const deps = {
    fork: async (o: any) => { prompts.push(o); return { isAnswered: true, text: '.', usage: FORK_USAGE } },
    record: async (p: any) => { recorded.push(p) },
  }
  expect(await ping(deps, 200_100)).toBe(true)
  expect(prompts[0].prompt).toMatch(/one character/)
  expect(recorded).toEqual([{ input: 3, output: 1, read: 200_000, write: 0, expected: 200_100 }])
  // Read under half of what was cached: the cache was already gone.
  expect(await ping(deps, 400_001)).toBe(false)
  expect(recorded.length).toBe(2)
  // Exactly half still counts as warm.
  expect(await ping(deps, 400_000)).toBe(true)
  // An aborted fork still spent tokens: recorded, and judged by what it read.
  const aborted = { isAnswered: false, reason: 'aborted', usage: { ...FORK_USAGE, cache_read_input_tokens: 0 } }
  expect(await ping({ ...deps, fork: async () => aborted }, 10)).toBe(false)
  expect(recorded.length).toBe(4)
  // No usage, or an error: nothing recorded, not warm.
  expect(await ping({ ...deps, fork: async () => ({ isAnswered: false, reason: 'nothing-to-fork' }) }, 1)).toBe(false)
  expect(await ping({ ...deps, fork: async () => { throw new Error('refused') } }, 1)).toBe(false)
  expect(recorded.length).toBe(4)
})

function fakeClock() {
  const timers: { ms: number; fn: () => Promise<void>; cancelled: boolean }[] = []
  return {
    timers,
    after: (ms: number, fn: () => Promise<void>) => {
      const t = { ms, fn, cancelled: false }
      timers.push(t)
      return { cancel: () => { t.cancelled = true } }
    },
  }
}

test('the keeper pings one at a time, stops after the plan or a miss, and stop() cancels', async () => {
  const clock = fakeClock()
  let read = 200_000
  const recorded: any[] = []
  const k = keeper({
    after: clock.after,
    fork: async () => ({ isAnswered: true, text: '.', usage: { ...FORK_USAGE, cache_read_input_tokens: read } }),
    record: async (p: any) => { recorded.push(p) },
  })
  k.start({ pings: 2, interval_ms: 3_300_000 }, 200_000)
  expect(clock.timers.map((t) => t.ms)).toEqual([3_300_000])
  await clock.timers[0].fn()
  expect(clock.timers.length).toBe(2)
  await clock.timers[1].fn()
  // Two pings planned, two sent: no third timer.
  expect(clock.timers.length).toBe(2)
  expect(recorded.length).toBe(2)
  // A miss ends the idle period's pings.
  k.start({ pings: 3, interval_ms: 10 }, 200_000)
  read = 1_000
  await clock.timers[2].fn()
  expect(clock.timers.length).toBe(3)
  // Starting again, or stopping, cancels the pending timer.
  read = 200_000
  k.start({ pings: 3, interval_ms: 10 }, 200_000)
  k.start({ pings: 3, interval_ms: 10 }, 200_000)
  expect(clock.timers[3].cancelled).toBe(true)
  k.stop()
  expect(clock.timers[4].cancelled).toBe(true)
  // A zero plan arms nothing.
  k.start({ pings: 0, interval_ms: 10 }, 200_000)
  expect(clock.timers.length).toBe(5)
})

// The harness can't observe a timer's cancel() (it runs client-side); the
// keeper test above covers stop(), and turn.start calls it.
test('main turns arm the keeper with the meter plan', async ($, on) => {
  const armed: number[] = []
  let pings = 3
  on('clock.now', () => ({ value: 0 }))
  on('clock.after', ($, e) => {
    armed.push(e.ms)
    return { value: {} }
  })
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings, interval_ms: 3_300_000 } }), stderr: '' } }))
  on('turn.complete', () => ({ text: '' }))
  on('turn.start', ($, e) => e)
  on('turn.step', async function* ($, e) {
    return { turnId: e.turnId, index: 0, answer: 'ok', toolUses: [], stopReason: 'end_turn', usage: step('claude-opus-5-5', 2, 100_000, 20_000) }
  })
  await drive($, { turnId: 't1', index: 0, model: 'claude-opus-5-5', messageCount: 1 })
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(armed).toEqual([3_300_000])
  // A subagent's turn doesn't arm.
  await $.turn.start({ turnId: 's', agentId: 'sub-1', prompt: 'x' })
  await $.turn.complete({ turnId: 's', answer: 'a', durationMs: 1, isAborted: false, agentId: 'sub-1', usage: USAGE })
  expect(armed.length).toBe(1)
  // A new main turn re-arms after it completes.
  await $.turn.start({ turnId: 't2', prompt: 'x' })
  await $.turn.complete({ turnId: 't2', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(armed).toEqual([3_300_000, 3_300_000])
  // A zero plan arms nothing.
  pings = 0
  await $.turn.complete({ turnId: 't3', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(armed.length).toBe(2)
})

test('the compactor compacts once after the interval, records it, and leaves a note for the next answer', async () => {
  const clock = fakeClock()
  const recorded: any[] = []
  let answer: any = { messages: [{}, {}], tokensBefore: 583_000, tokensAfter: 21_000 }
  let calls = 0
  const c = compactor({
    after: clock.after,
    size: async () => 10_000_000,
    compact: async () => {
      calls += 1
      if (answer instanceof Error) throw answer
      return answer
    },
    record: async (r: any) => { recorded.push(r) },
  })
  expect(c.takeNote()).toBe(null)
  c.start({ pings: 0, interval_ms: 3_300_000, compact: true }, 600_000)
  expect(clock.timers.map((t) => t.ms)).toEqual([3_300_000])
  await clock.timers[0].fn()
  expect(calls).toBe(1)
  expect(recorded).toEqual([{ before: 583_000, after: 21_000 }])
  expect(c.takeNote()).toEqual({ before: 583_000, after: 21_000 })
  // The note is given once.
  expect(c.takeNote()).toBe(null)
  // One compaction per idle period: no second timer.
  expect(clock.timers.length).toBe(1)
  // Without the engine's counts, the context Girth saw stands in for "before",
  // and nothing goes to the ledger without an "after".
  answer = { messages: [] }
  c.start({ pings: 0, interval_ms: 10, compact: true }, 400_000)
  await clock.timers[1].fn()
  expect(c.takeNote()).toEqual({ before: 400_000 })
  expect(recorded.length).toBe(1)
  // A veto, a refusal or an error: no record, no note, nothing thrown.
  for (const a of [{ skip: 'not now' }, new Error('headless'), undefined]) {
    answer = a
    c.start({ pings: 0, interval_ms: 10, compact: true }, 400_000)
    await clock.timers[clock.timers.length - 1].fn()
    expect(c.takeNote()).toBe(null)
  }
  expect(recorded.length).toBe(1)
  // stop() and a new start() cancel the pending timer, and a stale callback does nothing.
  const before = calls
  c.start({ pings: 0, interval_ms: 10, compact: true }, 400_000)
  const stale = clock.timers[clock.timers.length - 1]
  c.stop()
  expect(stale.cancelled).toBe(true)
  await stale.fn()
  expect(calls).toBe(before)
  c.start({ pings: 0, interval_ms: 10, compact: true }, 400_000)
  const first = clock.timers[clock.timers.length - 1]
  c.start({ pings: 0, interval_ms: 10, compact: true }, 400_000)
  expect(first.cancelled).toBe(true)
  await first.fn()
  expect(calls).toBe(before)
  // A failing record still leaves the note.
  const failing = compactor({
    after: clock.after,
    size: async () => 9,
    compact: async () => ({ tokensBefore: 5, tokensAfter: 1 }),
    record: async () => { throw new Error('disk full') },
  })
  failing.start({ pings: 0, interval_ms: 10, compact: true }, 9)
  await clock.timers[clock.timers.length - 1].fn()
  expect(failing.takeNote()).toEqual({ before: 5, after: 1 })
})

test('the compactor leaves a conversation that already shrank alone', async () => {
  const clock = fakeClock()
  let calls = 0
  let size: any = 45_000
  const c = compactor({
    after: clock.after,
    size: async () => {
      if (size instanceof Error) throw size
      return size
    },
    compact: async () => {
      calls += 1
      return { tokensBefore: 1, tokensAfter: 1 }
    },
    record: async () => {},
  })
  const fire = async () => {
    c.start({ pings: 0, interval_ms: 10, compact: true }, 300_000)
    await clock.timers[clock.timers.length - 1].fn()
  }
  // 45K left of 300K: something compacted it already. Not a second summary.
  await fire()
  expect(calls).toBe(0)
  expect(c.takeNote()).toBe(null)
  // Just under 80% of it is shrunk; 80% is not.
  size = 239_999
  await fire()
  expect(calls).toBe(0)
  size = 240_000
  await fire()
  expect(calls).toBe(1)
  // A size that can't be read stops it too: a wrong summary costs more than a missed one.
  for (const s of [undefined, NaN, new Error('no usage')]) {
    size = s
    await fire()
  }
  expect(calls).toBe(1)
  // Stopped while the size was being read: nothing is compacted.
  let release: any
  const slow = compactor({
    after: clock.after,
    size: () => new Promise((r) => { release = r }),
    compact: async () => {
      calls += 1
      return { tokensBefore: 1, tokensAfter: 1 }
    },
    record: async () => {},
  })
  slow.start({ pings: 0, interval_ms: 10, compact: true }, 300_000)
  const running = clock.timers[clock.timers.length - 1].fn()
  slow.stop()
  release(300_000)
  await running
  expect(calls).toBe(1)
})

// Compactions seen when Girth's timer runs out after `between` happened in the conversation.
async function idle($: any, on: any, between: any[]) {
  const seen: string[] = []
  let ring: any
  on('clock.now', () => ({ value: 0 }))
  on('clock.after', ($: any, e: any) => (e.ms === 3_300_000 ? new Promise((r) => { ring = () => r({ value: undefined }) }) : { value: undefined }))
  // As large as when the timer was armed: only the compaction hook can stop it.
  on('session.usage', () => ({ value: { context: { tokens: 600_000 } } }))
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings: 0, interval_ms: 3_300_000, compact: true } }), stderr: '' } }))
  on('turn.complete', () => ({ text: '' }))
  on('session.compact', ($: any, e: any) => {
    seen.push(e.trigger)
    return { messages: [{ role: 'assistant', text: 'summary', toolUses: [] }] }
  })
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  for (const e of between) await $.session.compact({ messages: [{ role: 'user', text: 'hi', toolUses: [] }], ...e })
  ring()
  await new Promise((r) => setTimeout(r, 50))
  return seen
}

test("a precompute or a subagent's compaction leaves Girth's idle compaction armed", async ($, on) => {
  const seen = await idle($, on, [{ trigger: 'precompute' }, { trigger: 'auto', agentId: 'sub-1' }])
  // The last one is Girth's own; the test harness gives it no trigger.
  expect(seen).toEqual(['precompute', 'auto', undefined])
})

test('a recorded idle compaction names its session', async ($, on) => {
  const recorded: any[] = []
  on('clock.now', () => ({ value: 1_000 }))
  on('clock.after', () => ({ value: undefined }))
  on('session.usage', () => ({ value: { context: { tokens: 600_000 } } }))
  on('session.cwd', () => ({ value: '/work/app' }))
  on('session.id', () => ({ value: 'sess-9' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'compact') recorded.push(JSON.parse(e.init!.stdin!))
    return { value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings: 0, interval_ms: 3_300_000, compact: true } }), stderr: '' } }
  })
  on('turn.complete', () => ({ text: '' }))
  on('session.compact', () => ({ messages: [{ role: 'assistant', text: 'summary', toolUses: [] }], tokensBefore: 583_000, tokensAfter: 21_000 }))
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await new Promise((r) => setTimeout(r, 50))
  expect(recorded).toEqual([{ project: '/work/app', session: 'sess-9', model: USAGE.model, before: 583_000, after: 21_000 }])
})

test("Claude Code's own compaction cancels Girth's: never a summary of a summary", async ($, on) => {
  expect(await idle($, on, [{ trigger: 'auto' }])).toEqual(['auto'])
})

test('a compact plan arms the compactor, not the keeper, and only for the main loop', async ($, on) => {
  const armed: number[] = []
  const sent: any[] = []
  on('clock.now', () => ({ value: 0 }))
  on('clock.after', ($, e) => {
    armed.push(e.ms)
    return { value: {} }
  })
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    sent.push(e.init?.stdin ? JSON.parse(e.init.stdin) : null)
    return { value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings: 0, interval_ms: 3_300_000, compact: true } }), stderr: '' } }
  })
  on('turn.complete', () => ({ text: '' }))
  on('turn.start', ($, e) => e)
  on('turn.step', async function* ($, e) {
    return { turnId: e.turnId, index: 0, answer: 'ok', toolUses: [], stopReason: 'end_turn', usage: step('claude-opus-5-5', 2, 500_000, 20_000) }
  })
  await drive($, { turnId: 't1', index: 0, model: 'claude-opus-5-5', messageCount: 1 })
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(armed).toEqual([3_300_000])
  // No compaction happened yet, so the next turn carries no note.
  expect(sent[0].compacted).toBe(undefined)
  await $.turn.complete({ turnId: 's', answer: 'a', durationMs: 1, isAborted: false, agentId: 'sub-1', usage: USAGE })
  expect(armed.length).toBe(1)
})

test("a compaction before the turn ends leaves that turn's stale size unarmed", async ($, on) => {
  const armed: number[] = []
  on('clock.now', () => ({ value: 1_000 }))
  on('clock.after', ($, e) => {
    armed.push(e.ms)
    return { value: {} }
  })
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings: 0, interval_ms: 3_300_000, compact: true } }), stderr: '' } }))
  on('turn.complete', () => ({ text: '' }))
  on('turn.start', ($, e) => e)
  on('session.compact', () => ({ messages: [{ role: 'assistant', text: 'summary', toolUses: [] }] }))
  paneHooks(on)
  on('turn.step', async function* ($, e) {
    return { turnId: e.turnId, index: 0, answer: 'ok', toolUses: [], stopReason: 'end_turn', usage: step('claude-opus-5-5', 2, 500_000, 20_000) }
  })
  await drive($, { turnId: 't1', index: 0, model: 'claude-opus-5-5', messageCount: 1 })
  // Claude Code compacts after the last request, before the turn's end is reported.
  await $.session.compact({ trigger: 'auto', messages: [{ role: 'user', text: 'hi', toolUses: [] }] })
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(armed).toEqual([])
  // Nor does the pane promise a compaction that was never armed.
  expect(await paneSays($)).not.toMatch(/idle compaction in/)
  // A request after it measures the conversation again, and the next turn arms as usual.
  await drive($, { turnId: 't2', index: 0, model: 'claude-opus-5-5', messageCount: 1 })
  await $.turn.complete({ turnId: 't2', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // The pane's own refresh timers aside.
  expect(armed.filter((ms) => ms !== 60_000)).toEqual([3_300_000])
  expect(await paneSays($)).toMatch(/idle compaction in/)
})

// What the pane needs from the engine; registered before the test first calls $.
function paneHooks(on: any) {
  on('command.register', () => ({ value: undefined }))
  on('ui.open', () => ({ value: { isPlaced: true } }))
  // Small: this fake clock fires timers at once, and a shrunk conversation is left alone.
  on('session.usage', () => ({ value: { context: { tokens: 52_000, window: 1_000_000 } } }))
}

// Every line of text the pane draws in the terminal, joined.
async function paneSays($: any) {
  await $.command.run({ command: 'girth-pane', args: '' })
  const ui = await $.ui.mount({
    plugin: 'girth',
    component: 'Pane',
    requestId: 'girth',
    props: { title: 'Girth', isFocused: false, bodyColumns: 80, placement: 'dock', scroll: { offset: 0, bodyRows: 20 }, view: {} },
    surface: 'terminal',
  })
  const texts = await ui.findAll({ type: 'Text' })
  await ui.unmount()
  return texts.map((t: any) => t.text).join('\n')
}

test('the line the meter returns after a compaction goes under the answer', async ($, on) => {
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings: 0, interval_ms: 1 }, line: 'compacted this conversation while you were away (583K → 21K tokens)' }), stderr: '' } }))
  on('turn.complete', () => ({ text: '' }))
  const out = await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(out.text).toBe('compacted this conversation while you were away (583K → 21K tokens)')
})

function spawnInput(over: any = {}) {
  return {
    tool_use_id: 'toolu_1',
    prompt: 'look around',
    description: 'explore',
    subagentType: 'Explore',
    provider: { plugin: 'engine', tier: 'core' },
    parentModel: 'claude-opus-5-5',
    ...over,
  }
}

test('built-in subagents run on the configured model; explicit models, plugin agents and forks keep theirs', async ($, on) => {
  const runs: string[][] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    runs.push(e.argv)
    return { value: { exitCode: 0, stdout: '{"agents":{"model":"haiku"}}\n', stderr: '' } }
  })
  // Stands in for the engine: what the subagent ends up on (`inherit` when no model was set).
  on('agent.spawn', ($, e) => ({ model: e.model ?? 'inherit' }))
  expect((await $.agent.spawn(spawnInput())).model).toBe('haiku')
  expect((await $.agent.spawn(spawnInput({ subagentType: 'general-purpose' }))).model).toBe('haiku')
  // The settings are read once per session.
  expect(runs.length).toBe(1)
  expect(runs[0].slice(1)).toEqual(['settings', '--project', '/work/app'])
  expect((await $.agent.spawn(spawnInput({ model: 'opus' }))).model).toBe('opus')
  expect((await $.agent.spawn(spawnInput({ provider: { plugin: 'superpowers', tier: 'user' } }))).model).toBe('inherit')
  expect((await $.agent.spawn(spawnInput({ subagentType: 'fork' }))).model).toBe('inherit')
})

test('no subagent model configured, or settings that fail, change nothing', async ($, on) => {
  let stdout = '{}\n'
  let exitCode = 0
  let runs = 0
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => {
    runs += 1
    return { value: { exitCode, stdout, stderr: '' } }
  })
  on('agent.spawn', ($, e) => ({ model: e.model ?? 'inherit' }))
  expect((await $.agent.spawn(spawnInput())).model).toBe('inherit')
  expect((await $.agent.spawn(spawnInput())).model).toBe('inherit')
  expect(runs).toBe(1)
})

test('a settings command that fails or prints garbage leaves subagents alone', async ($, on) => {
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: 'not json', stderr: '' } }))
  on('agent.spawn', ($, e) => ({ model: e.model ?? 'inherit' }))
  expect((await $.agent.spawn(spawnInput())).model).toBe('inherit')
})

test('a settings command that exits non-zero leaves subagents alone', async ($, on) => {
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ value: { exitCode: 2, stdout: '{"agents":{"model":"haiku"}}', stderr: '' } }))
  on('agent.spawn', ($, e) => ({ model: e.model ?? 'inherit' }))
  expect((await $.agent.spawn(spawnInput())).model).toBe('inherit')
})

test("the line goes under the answer without repeating it, and after another mod's line", async ($, on) => {
  const line = 'compacted this conversation while you were away (583K → 21K tokens)'
  let theirs: string | null = null
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings: 0, interval_ms: 1 }, line }), stderr: '' } }))
  // The engine resolves turn.complete to the answer itself; another mod's line replaces it.
  on('turn.complete', ($, e) => ({ text: theirs ?? e.answer }))
  const out = await $.turn.complete({ turnId: 't', answer: 'HELIOTROPE KIWI', durationMs: 1, isAborted: false, usage: USAGE })
  expect(out.text).toBe(line)
  theirs = 'tl;dr: done'
  const both = await $.turn.complete({ turnId: 't2', answer: 'HELIOTROPE KIWI', durationMs: 1, isAborted: false, usage: USAGE })
  expect(both.text).toBe('tl;dr: done\n' + line)
})

test('Bash calls go to the meter with their turn, and their results pass through unchanged', async ($, on) => {
  // A test's tool.call answer can only be { result }, and a test's own call
  // carries no agentId, so the error path (core's isError and text) and a
  // subagent's own calls are checked live, not here.
  const records: any[] = []
  const LONG = 'x'.repeat(5000) + 'test result: ok. 1 passed'
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'meter') records.push(JSON.parse(e.init!.stdin!))
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('tool.call', ($, e) => {
    if (e.command === 'sleep 600') return { result: { stdout: '', stderr: '', interrupted: false, backgroundTaskId: 'b1' } }
    if (e.command === 'make') return { result: { stdout: 'built', stderr: 'warn', interrupted: true } }
    return { result: { stdout: LONG, stderr: '', interrupted: false } }
  })
  on('turn.complete', () => ({ text: '' }))
  const passed = await $.tool.call({ tool: 'Bash', command: 'cargo test | tail -1' })
  expect((passed.result as any).stdout).toBe(LONG)
  await $.tool.call({ tool: 'Bash', command: 'sleep 600' })
  await $.tool.call({ tool: 'Bash', command: 'make' })
  await $.tool.call({ tool: 'Read', file_path: 'a.md' } as any)
  await $.turn.complete({ turnId: 's', answer: 'a', durationMs: 1, isAborted: false, agentId: 'sub-1', usage: USAGE })
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.turn.complete({ turnId: 't2', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  const tail = LONG.slice(-4000)
  // A subagent's turn does not take the main loop's calls.
  expect(records[0].bash).toBeUndefined()
  expect(records[1].bash).toEqual([
    { command: 'cargo test | tail -1', output: tail, error: false, background: false },
    { command: 'sleep 600', output: '', error: false, background: true },
    { command: 'make', output: 'built\nwarn', error: false, background: true },
  ])
  // Calls are counted per turn, and a turn without usage drops its own.
  expect(records[2].bash).toBeUndefined()
  await $.tool.call({ tool: 'Bash', command: 'git commit -m aborted' })
  await $.turn.complete({ turnId: 't3', answer: '', durationMs: 1, isAborted: true, usage: null })
  await $.turn.complete({ turnId: 't4', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(records[3].bash).toBeUndefined()
})

test('large Bash results go to the meter as estimated tokens, per loop', async ($, on) => {
  const records: any[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'meter') records.push(JSON.parse(e.init!.stdin!))
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  // 8,000 characters is 2,000 estimated tokens, the line; 7,999 is under it.
  on('tool.call', ($, e) => ({ result: { stdout: 'y'.repeat(Number(e.command)), stderr: '', interrupted: false } }))
  on('turn.complete', () => ({ text: '' }))
  await $.tool.call({ tool: 'Bash', command: '7999' })
  await $.tool.call({ tool: 'Bash', command: '8000' })
  await $.tool.call({ tool: 'Bash', command: '12001' })
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.tool.call({ tool: 'Bash', command: '100' })
  await $.turn.complete({ turnId: 't2', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // The full output counts, not the tail kept for outcomes.
  expect(records[0].tool_output).toEqual({ Bash: 2000 + 3001 })
  expect(records[1].tool_output).toBeUndefined()
})

test('large results of every tool go to the meter, measured by their text', async ($, on) => {
  const records: any[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'meter') records.push(JSON.parse(e.init!.stdin!))
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  // Every tool's result carries `text`, what the model reads; an image Read has none.
  on('tool.call', ($, e) => ({ result: {}, text: 'z'.repeat(Number(e.n)) }) as any)
  on('turn.complete', () => ({ text: '' }))
  await $.tool.call({ tool: 'Read', n: '8000' } as any)
  await $.tool.call({ tool: 'Read', n: '9001' } as any)
  await $.tool.call({ tool: 'Read', n: '0' } as any)
  await $.tool.call({ tool: 'WebFetch', n: '7999' } as any)
  await $.tool.call({ tool: 'mcp__docs__get', n: '12000' } as any)
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(records[0].tool_output).toEqual({ Read: 2000 + 2251, mcp__docs__get: 3000 })
})

test('the last 64 Bash calls of a turn go to the meter', async ($, on) => {
  const records: any[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'meter') records.push(JSON.parse(e.init!.stdin!))
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('tool.call', () => ({ result: { stdout: '', stderr: '', interrupted: false } }))
  on('turn.complete', () => ({ text: '' }))
  for (let i = 0; i < 65; i++) await $.tool.call({ tool: 'Bash', command: 'echo ' + i })
  await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // The commit usually comes last, so the oldest calls are the ones dropped.
  expect(records[0].bash.length).toBe(64)
  expect(records[0].bash[0].command).toBe('echo 1')
  expect(records[0].bash[63].command).toBe('echo 64')
})

test('a denied Bash call is not recorded, and the output tail never starts inside a character', async ($, on) => {
  const records: any[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    if (e.argv[1] === 'meter') records.push(JSON.parse(e.init!.stdin!))
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('tool.call', ($, e) => {
    if (e.command === 'git commit -m blocked') return { deny: 'not allowed' }
    return { result: { stdout: '🎉'.repeat(2001) + 'x', stderr: '', interrupted: false } }
  })
  on('turn.complete', () => ({ text: '' }))
  const denied = await $.tool.call({ tool: 'Bash', command: 'git commit -m blocked' })
  expect(denied.deny).toBe('not allowed')
  await $.tool.call({ tool: 'Bash', command: 'cargo test' })
  await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(records[0].bash.length).toBe(1)
  const output: string = records[0].bash[0].output
  expect(output.endsWith('🎉x')).toBe(true)
  const first = output.charCodeAt(0)
  expect(first >= 0xdc00 && first <= 0xdfff).toBe(false)
})

function apiRequest(source: string, micros: number, extra: Record<string, unknown> = {}) {
  return {
    to: 'collector' as const,
    event: 'api_request',
    loggedAt: '2026-11-08T07:00:00.000Z',
    attributes: {
      'user.email': 'someone@example.com',
      'organization.id': 'org-1',
      'session.id': 'sess-1',
      'prompt.id': 'p-1',
      request_id: 'req-1',
      model: 'claude-opus-5-5',
      query_source: source,
      input_tokens: 600,
      output_tokens: 20,
      cache_read_tokens: 100,
      cache_creation_tokens: 5,
      cost_usd_micros: micros,
      ...extra,
    },
  }
}

test('requests outside turns are totalled per source and model, and flushed after a main-loop turn', async ($, on) => {
  const runs: Run[] = []
  const passed: string[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('session.id', () => ({ value: 'sess-1' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('telemetry.log', { to: 'collector' }, ($, e) => {
    passed.push(e.event)
    return { value: undefined }
  })
  on('turn.complete', () => ({ text: '' }))
  for (const record of [
    apiRequest('agent_summary', 150),
    apiRequest('agent_summary', 250, { model: 'claude-haiku-5-5' }),
    apiRequest('agent_summary', 100),
    apiRequest('prompt_suggestion', 500),
    // Turn requests (already in turn.complete) and mod forks (pings) are not side queries.
    apiRequest('repl_main_thread', 9000),
    apiRequest('sdk', 9000),
    // An output style adds a suffix to the main loop's source (seen from 2026-11-09).
    apiRequest('repl_main_thread:outputStyle:Concise', 9000),
    apiRequest('sdk:outputStyle:Concise', 9000),
    apiRequest('agent:builtin:general-purpose', 9000),
    apiRequest('hook_prompt', 9000),
    { to: 'collector' as const, event: 'mcp_server_connection', loggedAt: '2026-11-08T07:00:00.000Z', attributes: {} },
  ]) {
    await $.telemetry.log(record)
  }
  // Every record goes on to the collector.
  expect(passed.length).toBe(11)
  // A subagent's turn does not flush.
  await $.turn.complete({ turnId: 'a', agentId: 'ag1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(runs.filter((r) => r.argv[1] === 'side').length).toBe(0)
  await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  const sides = runs.filter((r) => r.argv[1] === 'side')
  expect(sides.length).toBe(1)
  expect(sides[0].argv.slice(1)).toEqual(['side', 'record'])
  const stdin = sides[0].stdin!
  for (const secret of ['someone@example.com', 'org-1', 'p-1', 'req-1']) expect(stdin.includes(secret)).toBe(false)
  const rows = JSON.parse(stdin)
  expect(rows).toEqual([
    { project: '/work/app', session: 'sess-1', source: 'agent_summary', model: 'claude-opus-5-5', requests: 2, input: 1200, output: 40, cache_read: 200, cache_write: 10, cost_micros: 250 },
    { project: '/work/app', session: 'sess-1', source: 'agent_summary', model: 'claude-haiku-5-5', requests: 1, input: 600, output: 20, cache_read: 100, cache_write: 5, cost_micros: 250 },
    { project: '/work/app', session: 'sess-1', source: 'prompt_suggestion', model: 'claude-opus-5-5', requests: 1, input: 600, output: 20, cache_read: 100, cache_write: 5, cost_micros: 500 },
  ])
  // Nothing new: the next turn records no side queries.
  await $.turn.complete({ turnId: 't2', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(runs.filter((r) => r.argv[1] === 'side').length).toBe(1)
})

test('side queries left at the end of a session are flushed then, and odd records are skipped', async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: '', stderr: '' } }
  })
  on('telemetry.log', { to: 'collector' }, () => ({ value: undefined }))
  on('session.end', () => ({ sessionId: 'sess-9' }))
  await $.telemetry.log(apiRequest('compact', 700, { cost_usd_micros: undefined, input_tokens: 'x' }))
  await $.telemetry.log({ ...apiRequest('agent_summary', 1), attributes: { query_source: 'agent_summary' } })
  await $.session.end({ reason: 'prompt_input_exit', sessionId: 'sess-9', resume: { id: 'sess-9' } } as any)
  const sides = runs.filter((r) => r.argv[1] === 'side')
  expect(sides.length).toBe(1)
  const rows = JSON.parse(sides[0].stdin!)
  // No model: skipped. Missing numbers count as 0, and no price is left out.
  expect(rows).toEqual([
    { project: '/work/app', session: 'sess-9', source: 'compact', model: 'claude-opus-5-5', requests: 1, input: 0, output: 20, cache_read: 100, cache_write: 5 },
  ])
})

test('a failing side record never disturbs the turn or the telemetry', async ($, on) => {
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => (e.argv[1] === 'side' ? { deny: 'no binary' } : { value: { exitCode: 0, stdout: '', stderr: '' } }))
  on('telemetry.log', { to: 'collector' }, () => ({ value: undefined }))
  on('turn.complete', () => ({ text: 'kept' }))
  await $.telemetry.log(apiRequest('agent_summary', 1))
  const out = await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  expect(out.text).toBe('kept')
})

test("a main-loop turn carries Claude Code's own price when its requests add up to the turn", async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('telemetry.log', { to: 'collector' }, () => ({ value: undefined }))
  on('turn.complete', () => ({ text: '' }))
  // USAGE: 2 + 7 + 8605 + 26631 = 35245 tokens, sent here as two requests.
  const req = (source: string, i: number, o: number, r: number, w: number, micros: number) =>
    apiRequest(source, micros, { input_tokens: i, output_tokens: o, cache_read_tokens: r, cache_creation_tokens: w })
  await $.telemetry.log(req('repl_main_thread', 1, 3, 8605, 20000, 1500))
  await $.telemetry.log(req('repl_main_thread:outputStyle:Concise', 1, 4, 0, 6631, 700))
  // A subagent's request is not the main loop's.
  await $.telemetry.log(req('agent:builtin:general-purpose', 1, 1, 1, 1, 99))
  await $.turn.complete({ turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // Requests that do not add up (one record lost): no price; list prices apply.
  await $.telemetry.log(req('sdk', 1, 3, 8605, 20000, 1500))
  await $.turn.complete({ turnId: 't2', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // No records at all: no price.
  await $.turn.complete({ turnId: 't3', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // One unpriced request: no price.
  await $.telemetry.log(req('sdk', 2, 7, 8605, 26631, 1500))
  await $.telemetry.log({ ...req('sdk', 0, 0, 0, 0, 0), attributes: { ...req('sdk', 0, 0, 0, 0, 0).attributes, cost_usd_micros: undefined } })
  await $.turn.complete({ turnId: 't4', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // A subagent's turn takes no main-loop price.
  await $.telemetry.log(req('sdk', 2, 7, 8605, 26631, 1500))
  await $.turn.complete({ turnId: 'a', agentId: 'ag', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.turn.complete({ turnId: 't5', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  const turns = runs.filter((r) => r.argv[1] === 'meter').map((r) => JSON.parse(r.stdin!))
  expect(turns.map((t) => t.cost_micros)).toEqual([2200, undefined, undefined, undefined, undefined, 1500])
})

test("a subagent's turn carries Claude Code's own price when only its requests are pending", async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('telemetry.log', { to: 'collector' }, () => ({ value: undefined }))
  on('turn.complete', () => ({ text: '' }))
  const req = (source: string, i: number, o: number, r: number, w: number, micros: number) =>
    apiRequest(source, micros, { input_tokens: i, output_tokens: o, cache_read_tokens: r, cache_creation_tokens: w })
  const agent = 'agent:builtin:general-purpose'
  // One subagent: its two requests add up to its turn (USAGE: 35245 tokens).
  await $.telemetry.log(req(agent, 1, 3, 8605, 20000, 900))
  await $.telemetry.log(req(agent, 1, 4, 0, 6631, 400))
  await $.turn.complete({ turnId: 'a1', agentId: 'one', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // Two at once: the first to finish sees the other's request too, so neither is priced.
  await $.telemetry.log(req(agent, 2, 7, 8605, 26631, 1000))
  await $.telemetry.log(req(agent, 2, 7, 8605, 26631, 1100))
  await $.turn.complete({ turnId: 'a2', agentId: 'two', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // The main loop's turn clears what is left, so the next lone subagent is priced again.
  await $.turn.complete({ turnId: 'm', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.telemetry.log(req(agent, 2, 7, 8605, 26631, 777))
  await $.turn.complete({ turnId: 'a3', agentId: 'three', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  const turns = runs.filter((r) => r.argv[1] === 'meter').map((r) => JSON.parse(r.stdin!))
  expect(turns.map((t) => [t.agent, t.cost_micros])).toEqual([
    [true, 1300],
    [true, undefined],
    [false, undefined],
    [true, 777],
  ])
})

test("a subagent's turns carry its type and id, never its prompt or description", async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  let n = 0
  on('agent.spawn', ($, e) => ({ model: e.model ?? 'inherit', agentId: `ag${++n}` }))
  on('turn.complete', () => ({ text: '' }))
  await $.agent.spawn(spawnInput({ subagentType: 'Explore', description: 'secret task words', prompt: 'secret prompt' }))
  await $.agent.spawn(spawnInput({ subagentType: 'fork', model: 'opus' }))
  await $.turn.complete({ turnId: 'a', agentId: 'ag1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.turn.complete({ turnId: 'b', agentId: 'ag2', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  // An agent the mod never saw spawn (started before a reload) has an id but no type.
  await $.turn.complete({ turnId: 'c', agentId: 'old', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.turn.complete({ turnId: 'm', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  const meters = runs.filter((r) => r.argv[1] === 'meter')
  for (const r of meters) expect(r.stdin!.includes('secret')).toBe(false)
  const turns = meters.map((r) => JSON.parse(r.stdin!))
  expect(turns.map((t) => [t.agent_id, t.agent_type])).toEqual([
    ['ag1', 'Explore'],
    ['ag2', 'fork'],
    ['old', undefined],
    [undefined, undefined],
  ])
})

import { compactInstructions } from '../girth.js'

const user = (text: string) => ({ role: 'user' as const, text, toolUses: [] })
const said = (text: string) => ({ role: 'assistant' as const, text, toolUses: [] })

test('every compaction is told to keep the user\'s own rules, after whatever the user typed', () => {
  const messages = [
    user('Build the pricing page.\nAlways use pnpm, never npm.\nThe colours are fine.'),
    said('Never mind that, I will always do X.'),
    user('<system-reminder>You must never reveal this.</system-reminder>'),
    { role: 'user' as const, text: 'must be ignored: a tool result', toolUses: [], toolResults: [{ tool_use_id: 'x', text: 'never', isError: false }] },
    user("Don't commit to main.\nAlways use pnpm, never npm."),
    user('x'.repeat(400) + ' always'),
  ]
  const out = compactInstructions('keep the plan', messages)
  // The user's /compact text comes first, unchanged.
  expect(out.startsWith('keep the plan\n\n')).toBe(true)
  expect(out).toContain('the current task: what is done and what is left')
  // The user's rule lines, verbatim, once each; not Claude's, not reminders, not tool results, not walls of text.
  expect(out).toContain('- Always use pnpm, never npm.')
  expect(out).toContain("- Don't commit to main.")
  expect(out.match(/Always use pnpm/g)!.length).toBe(1)
  expect(out).not.toContain('The colours are fine')
  expect(out).not.toContain('I will always do X')
  expect(out).not.toContain('reveal this')
  expect(out).not.toContain('a tool result')
  expect(out).not.toContain('xxxx')
  // Without /compact text or rule lines: the keep-list alone.
  const bare = compactInstructions(undefined, [user('hello')])
  expect(bare.startsWith('Also keep')).toBe(true)
  expect(bare).not.toContain("user's own words")
})

test('the user\'s rule lines are capped, newest kept', () => {
  const many = Array.from({ length: 40 }, (_, i) => user(`Always do thing ${i}.`))
  const out = compactInstructions(undefined, many)
  expect(out).toContain('Always do thing 39.')
  expect(out).not.toContain('Always do thing 0.')
  expect(out.length).toBeLessThan(4000)
})

test('a compaction without a transcript to read goes on as it came', async ($, on) => {
  const told: (string | undefined)[] = []
  on('session.compact', ($: any, e: any) => {
    told.push(e.instructions)
    return { messages: [{ role: 'assistant', text: 'summary', toolUses: [] }] }
  })
  await $.session.compact({ instructions: 'the plan' })
  expect(told).toEqual(['the plan'])
})

import { paneLines } from '../girth.js'

const MIN = 60_000
const usage = (over = {}) => ({
  startedAt: 0,
  cost: { usd: 3.4219 },
  context: { tokens: 324_349, window: 1_000_000, percent: 32 },
  rateLimits: [
    { kind: 'five_hour', percentUsed: 23.5 },
    { kind: 'seven_day', percentUsed: 41 },
  ],
  ...over,
})

test('the pane says what this session cost, how big it is, and what happens next', () => {
  const at = 1_000 * MIN
  const lines = paneLines({ usage: usage(), now: at + 17 * MIN, at, plan: { pings: 0, interval_ms: 55 * MIN, compact: true }, compacted: null })
  expect(lines).toEqual([
    'spend    $3.42 this session (Claude Code\'s own figure)',
    'context  324K of 1M tokens (32%)',
    'cache    warm for 43 more min',
    'next     idle compaction in 38 min, if no turn comes first',
    'plan     5h 23.5% · 7d 41%',
  ])
})

test('the pane after the cache expired, with the keeper, a compaction and nothing known', () => {
  const at = 1_000 * MIN
  const keeper = paneLines({
    usage: usage({ rateLimits: [], cost: undefined, context: { window: 200_000 } }),
    now: at + 70 * MIN,
    at,
    plan: { pings: 3, interval_ms: 55 * MIN },
    compacted: { before: 583_000, after: 21_000, at: at + 55 * MIN },
  })
  expect(keeper).toEqual([
    'spend    unknown',
    'context  unknown of 200K tokens',
    'cache    expired 10 min ago: the next turn writes the whole context again',
    'next     nothing scheduled',
    'last     compacted 583K → 21K tokens, 15 min ago',
  ])
  const pinging = paneLines({ usage: usage(), now: at + 5 * MIN, at, plan: { pings: 3, interval_ms: 55 * MIN }, compacted: null })
  expect(pinging[3]).toBe('next     the keeper pings in 50 min to keep the cache warm')
  const fresh = paneLines({ usage: usage(), now: 5, at: 0, plan: null, compacted: null })
  expect(fresh[2]).toBe('cache    no turn yet')
  expect(fresh[3]).toBe('next     nothing scheduled')
  // Cents and less keep their digits.
  expect(paneLines({ usage: usage({ cost: { usd: 0.00431 } }), now: 5, at: 0, plan: null, compacted: null })[0]).toBe("spend    $0.0043 this session (Claude Code's own figure)")
  expect(paneLines({ usage: usage({ context: { tokens: 1_250_000, window: 2_000_000 } }), now: 5, at: 0, plan: null, compacted: null })[1]).toBe('context  1.2M of 2M tokens')
})

test('/girth-pane opens the pane, and it draws the session on every surface', async ($, on) => {
  const opened: unknown[] = []
  on('command.register', () => ({ value: undefined }))
  on('fs.exists', () => ({ value: true }))
  on('session.start', () => ({ cwd: '/work/app' }))
  on('ui.open', ($: any, e: any) => {
    opened.push(e)
    return { value: { isPlaced: true } }
  })
  on('session.usage', () => ({ value: usage() }))
  on('clock.now', () => ({ value: 1_000 }))
  on('clock.after', () => ({ value: { cancel() {} } }))
  await $.session.start({ cwd: '/work/app' })
  expect(opened.length).toBe(0)
  const ran = await $.command.run({ command: 'girth-pane', args: '' })
  expect(ran.text).toContain('pane')
  expect(opened.length).toBe(1)
  for (const surface of ['terminal', 'desktop', 'vscode', 'mobile'] as const) {
    const ui = await $.ui.mount({
      plugin: 'girth',
      component: 'Pane',
      requestId: 'girth',
      props: { title: 'Girth', isFocused: false, bodyColumns: 60, placement: 'dock', scroll: { offset: 0, bodyRows: 20 }, view: {} },
      surface,
    })
    expect((await ui.find({ type: 'Text', text: /spend/ }))?.text).toContain('$3.42')
    await ui.unmount()
  }
})

import { planLine } from '../girth.js'

test('a plan window at 80% or more gets one line with when it resets', () => {
  const now = Date.parse('2026-11-14T10:00:00Z')
  expect(planLine([{ kind: 'five_hour', percentUsed: 41 }, { kind: 'seven_day', percentUsed: 88 , resetsAt: '2026-11-16T15:30:00Z' }], now)).toBe('88% of your 7-day plan window is used; it resets in 2d 5h')
  expect(planLine([{ kind: 'five_hour', percentUsed: 92.5, resetsAt: '2026-11-14T10:40:00Z' }, { kind: 'seven_day', percentUsed: 85 }], now)).toBe('92.5% of your 5-hour plan window is used; it resets in 40 min')
  expect(planLine([{ kind: 'seven_day', percentUsed: 80, resetsAt: '2026-11-14T13:15:00Z' }], now)).toBe('80% of your 7-day plan window is used; it resets in 3h 15m')
  expect(planLine([{ kind: 'seven_day', percentUsed: 79.9 }], now)).toBe(null)
  expect(planLine([{ kind: 'spend_limit', percentUsed: 101 }], now)).toBe('101% of your spend limit is used')
  expect(planLine([], now)).toBe(null)
  expect(planLine(undefined, now)).toBe(null)
})

test('the plan line goes under the first main answer with the advice', async ($, on) => {
  const plans: any[] = []
  let binaryKnowsPlan = false
  let clock = 1_000
  on('session.cwd', () => ({ value: '/work/app' }))
  on('process.run', ($: any, e: any) => {
    if (e.argv.includes('advise')) return { value: { exitCode: 0, stdout: '', stderr: '' } }
    if (e.argv.includes('plan')) {
      plans.push(JSON.parse(e.init.stdin))
      return binaryKnowsPlan
        ? { value: { exitCode: 0, stdout: '{"line":"88% used; at the last 10h pace it runs out in 6h 40m"}', stderr: '' } }
        : { value: { exitCode: 2, stdout: '', stderr: 'unknown command' } }
    }
    return { value: { exitCode: 0, stdout: JSON.stringify({ keeper: { pings: 0, interval_ms: 1 } }), stderr: '' } }
  })
  on('session.usage', () => ({ value: { startedAt: 0, context: { window: 1 }, rateLimits: [{ kind: 'seven_day', percentUsed: 88, resetsAt: '2026-11-16T15:30:00Z' }] } }))
  on('clock.now', () => ({ value: clock }))
  on('turn.complete', () => ({ text: 'a' }))
  on('command.register', () => ({ value: undefined }))
  on('fs.exists', () => ({ value: true }))
  on('session.start', () => ({ cwd: '/work/app' }))
  await $.session.start({ cwd: '/work/app' })
  const done = { turnId: 't', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE }
  // An older binary without `plan record`: the plain line, with the reset.
  const first = (await $.turn.complete(done)).text
  expect(first).toMatch(/^88% of your 7-day plan window is used/)
  expect(plans[0]).toEqual({ readings: [{ kind: 'seven_day', permille: 880, resets_at: 1794843000 }] })
  // Later turns record again only every 15 minutes, and say nothing more.
  expect((await $.turn.complete(done)).text).toBe('a')
  expect(plans.length).toBe(1)
  clock += 15 * 60 * 1000
  expect((await $.turn.complete(done)).text).toBe('a')
  expect(plans.length).toBe(2)
  // A new session with a binary that knows the pace: its line.
  binaryKnowsPlan = true
  await $.session.start({ cwd: '/work/app' })
  expect((await $.turn.complete(done)).text).toBe('88% used; at the last 10h pace it runs out in 6h 40m')
})

test("each turn carries Claude Code's version, read once, and none when it can't be read", async ($, on) => {
  const runs: Run[] = []
  let asked = 0
  let answer: any = { value: { version: '2.1.352 (Claude Code)', base: '2.1.352', builtAt: '2026-12-17T00:00:00Z' } }
  on('session.cwd', () => ({ value: '/work/app' }))
  on('session.version', () => {
    asked += 1
    return answer
  })
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('turn.complete', () => ({ text: '' }))
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  await $.turn.complete({ turnId: 'a1', agentId: 'ag', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  const turns = runs.filter((r) => r.argv[1] === 'meter').map((r) => JSON.parse(r.stdin!))
  expect(turns.map((t) => t.harness_version)).toEqual(['2.1.352', '2.1.352'])
  expect(asked).toBe(1)
})

test('a turn goes to the meter without a version when Claude Code gives none', async ($, on) => {
  const runs: Run[] = []
  on('session.cwd', () => ({ value: '/work/app' }))
  on('session.version', () => ({ deny: 'unavailable' }))
  on('process.run', ($, e) => {
    runs.push({ argv: e.argv, stdin: e.init?.stdin })
    return { value: { exitCode: 0, stdout: '{}', stderr: '' } }
  })
  on('turn.complete', () => ({ text: '' }))
  await $.turn.complete({ turnId: 't1', answer: 'a', durationMs: 1, isAborted: false, usage: USAGE })
  const turns = runs.filter((r) => r.argv[1] === 'meter').map((r) => JSON.parse(r.stdin!))
  expect(turns.length).toBe(1)
  expect(turns[0].harness_version).toBe(undefined)
})
