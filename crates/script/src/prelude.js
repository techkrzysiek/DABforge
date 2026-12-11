// What a station script finds besides the language itself: console.log, http.get and schedule.
// DABforge calls the script through __dabforge_call; nothing here reads a file or the network.
;(() => {
  'use strict'
  const MAX_LOG = 50
  let log = []
  let wanted = {}
  let answers = {}
  let plan = { every_s: 0, cron: [] }

  const shown = (v) => {
    if (typeof v === 'string') return v
    if (v instanceof Error) return String(v)
    try {
      const j = JSON.stringify(v)
      return j === undefined ? String(v) : j
    } catch (e) {
      return String(v)
    }
  }
  const say = (...args) => {
    if (log.length < MAX_LOG) log.push(args.map(shown).join(' ').slice(0, 1000))
  }
  globalThis.console = Object.freeze({ log: say, info: say, warn: say, error: say, debug: say })

  globalThis.http = Object.freeze({
    // The last answer of the address, null until the first one came. DABforge fetches it in the
    // background every every_s seconds and calls the script again when the answer changes.
    get(url, options) {
      url = String(url)
      const o = options || {}
      const headers = {}
      for (const [k, v] of Object.entries(o.headers || {})) headers[String(k)] = String(v)
      wanted[url] = { every_s: Number(o.every_s) || 60, headers }
      const a = answers[url]
      if (!a) return null
      return Object.assign({}, a, { json: () => JSON.parse(a.text) })
    },
  })

  globalThis.schedule = Object.freeze({
    // dls(ctx) also every so many seconds (ctx.event "every"); 0: no more
    every(seconds) {
      plan.every_s = Math.max(0, Number(seconds) || 0)
    },
    // dls(ctx) also at the times of a cron line, "minute hour day month weekday" (ctx.event "cron",
    // ctx.job the name)
    cron(spec, name) {
      spec = String(spec)
      name = name === undefined ? spec : String(name)
      if (!plan.cron.some((c) => c.spec === spec && c.name === name)) plan.cron.push({ spec, name })
    },
    // neither any more
    clear() {
      plan = { every_s: 0, cron: [] }
    },
  })

  // a function written as `const dls = ...` is no property of globalThis: looked up by its name
  const find = (name) => {
    if (typeof globalThis[name] === 'function') return globalThis[name]
    try {
      const f = (0, eval)(name)
      return typeof f === 'function' ? f : null
    } catch (e) {
      return null
    }
  }

  Object.defineProperty(globalThis, '__dabforge_call', {
    value: (name, input, got) => {
      log = []
      wanted = {}
      answers = JSON.parse(got)
      let out = null
      let error = null
      const f = find(name)
      if (!f) {
        error = `the script has no function ${name}(ctx)`
      } else {
        try {
          out = f(JSON.parse(input))
        } catch (e) {
          error = { text: String(e), stack: e && typeof e.stack === 'string' ? e.stack : '' }
        }
      }
      try {
        return JSON.stringify({ out: out === undefined ? null : out, error, log, wanted, schedule: plan })
      } catch (e) {
        return JSON.stringify({ out: null, error: { text: `what ${name}(ctx) gave is no text: ${e}`, stack: '' }, log, wanted, schedule: plan })
      }
    },
  })
})()
