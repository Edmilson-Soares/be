import { test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import * as core from '../src/core.ts'

const here = import.meta.dirname
const lang = join(here, '../../..')
const be = join(lang, 'bin/be')

test('declarations: the top level and the members of structs', () => {
  const text = [
    '// fn comment()',
    'export const limit = 10',
    'export struct Conta {',
    '    saldo: int',
    '    new(saldo: int) { self.saldo = saldo }',
    '    fn soma(n: int): int { let local = 1 return self.saldo + n }',
    '}',
    'let text = "fn no() {"',
    'fn main() {',
    '    let inner = { "a": 1 }',
    '    print(`${new Conta(1).soma(2)} }`)',
    '}',
    'fn depois() { }',
  ].join('\n')
  const found = core.declarations(text).map((d) => `${d.parent ?? ''}.${d.name}:${d.kind}`)
  assert.deepEqual(found, ['.limit:constant', '.Conta:struct', 'Conta.saldo:field', 'Conta.new:method', 'Conta.soma:method', '.text:variable', '.main:function', '.depois:function'])
  const main = core.declarations(text).find((d) => d.name === 'main')!
  assert.equal(text.slice(main.start, main.end), 'main')
  assert.ok(text.slice(main.start, main.stop).endsWith('}`)\n}'))
})

test('main and imports', () => {
  assert.ok(core.hasMain('fn main() { }'))
  assert.ok(!core.hasMain('// fn main()\nfn mainly() { }\nconst a = "\\nfn main()"'))
  const [a, b, c] = core.imports('import { x, y as z } from "./m"\nimport * as m from "../n"\nimport k from "pkg"')
  assert.deepEqual([...a!.names], [['x', 'x'], ['z', 'y']])
  assert.deepEqual([b!.modules, b!.path, c!.modules, c!.path], [['m'], '../n', ['k'], 'pkg'])
})

test('where be is', () => {
  const home = mkdtempSync(join(tmpdir(), 'be-vscode-'))
  assert.equal(core.findBe('', { HOME: home, PATH: '/nothing' }), undefined)
  assert.equal(core.findBe('~/x/be', { HOME: home }), join(home, 'x/be'))
  mkdirSync(join(home, '.be/bin'), { recursive: true })
  writeFileSync(join(home, '.be/bin/be'), '')
  chmodSync(join(home, '.be/bin/be'), 0o755)
  assert.equal(core.findBe('', { HOME: home, PATH: '/nothing' }), join(home, '.be/bin/be'))
})

test('errors of the compiler', { skip: !existsSync(be) && 'build the compiler first: scripts/install.sh' }, () => {
  const check = (text: string) => core.parseReport(spawnSync(be, ['check', '--json', '--stdin', 'new.bex'], { input: text, encoding: 'utf8' }).stdout)
  assert.equal(check('fn main() { }'), undefined)
  const r = check('fn main() {\n    print(missing)\n}\n')!
  assert.deepEqual([r.file, r.line, r.column, r.endColumn], ['new.bex', 2, 11, 18])
  const root = mkdtempSync(join(tmpdir(), 'be-vscode-'))
  execFileSync(be, ['new', 'app'], { cwd: root })
  assert.equal(core.entryOf(core.projectOf(join(root, 'app/src/other.bex'))!), join(root, 'app/src/main.bex'))
})

test('every snippet compiles', { skip: !existsSync(be) && 'build the compiler first: scripts/install.sh' }, () => {
  const snippets: Record<string, { prefix: string; body: string[] }> = JSON.parse(readFileSync(join(here, '../snippets/be.json'), 'utf8'))
  const top = new Set(['main', 'fn', 'fne', 'struct', 'import'])
  const before = 'const list = [1]\n  const condition = true\n  const channel = chan<int>(1)\n'
  for (const { prefix, body } of Object.values(snippets)) {
    if (prefix === 'import' || prefix === 'test') continue
    const rest = prefix === 'fn' ? 'return n' : ''
    const text = body.join('\n').replace(/\$\{\d+:([^}]*)\}/g, '$1').replace('$0', rest)
    const helper = 'fn call(): (int, error) { return 1, nil }\n'
    const file = prefix === 'main' ? text : top.has(prefix) ? `${text}\nfn main() { }` : `${helper}fn main() {\n  ${before}${text}\n}`
    const r = spawnSync(be, ['check', '--json', '--stdin', 'new.bex'], { input: file, encoding: 'utf8' })
    assert.equal(r.stdout, '', `${prefix}:\n${file}`)
  }
})

// the grammar, with the engine that VS Code uses
const require = createRequire(import.meta.url)
const { Registry, INITIAL } = require('vscode-textmate') as typeof import('vscode-textmate')
const onig = require('vscode-oniguruma') as typeof import('vscode-oniguruma')

async function grammar() {
  await onig.loadWASM(readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm')).buffer as ArrayBuffer).catch(() => {})
  const registry = new Registry({
    onigLib: Promise.resolve({ createOnigScanner: (p) => new onig.OnigScanner(p), createOnigString: (s) => new onig.OnigString(s) }),
    loadGrammar: async () => JSON.parse(readFileSync(join(here, '../syntaxes/be.tmLanguage.json'), 'utf8')),
  })
  return (await registry.loadGrammar('source.be'))!
}

test('grammar', async () => {
  const g = await grammar()
  const scope = (line: string, word: string) => {
    const at = line.indexOf(word)
    return g.tokenizeLine(line, INITIAL).tokens.find((t) => t.startIndex <= at && at < t.endIndex)!.scopes.at(-1)
  }
  assert.equal(scope('export fn soma(n: int): int {', 'soma'), 'entity.name.function.be')
  assert.equal(scope('be work(c)', 'be'), 'keyword.control.task.be')
  assert.equal(scope('    let be = 1', 'be'), 'variable.other.be')
  assert.equal(scope('const c = new m.Conta(1)', 'Conta'), 'entity.name.type.struct.be')
  assert.equal(scope('print(`a ${f(x)} b`)', 'f('), 'entity.name.function.call.be')
  assert.equal(scope('print(`a ${f(x)} b`)', ' b'), 'string.template.be')
  assert.equal(scope('print("// no")', '// no'), 'string.quoted.double.be')
  assert.equal(scope('case timeout(20ms) { }', '20ms'), 'constant.numeric.be')
  assert.equal(scope('let p: map<str, int>', 'map'), 'support.type.be')
  assert.equal(scope('x.default', 'default'), 'source.be')
})

test('no example leaves a string or a brace open', async () => {
  const g = await grammar()
  const folder = join(lang, 'examples')
  for (const file of readdirSync(folder).filter((f) => f.endsWith('.bex'))) {
    let state = INITIAL
    for (const line of readFileSync(join(folder, file), 'utf8').split('\n')) state = g.tokenizeLine(line, state).ruleStack
    assert.equal(state.depth, 1, file)
  }
})
