import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import test from 'node:test'

const source=readFileSync(new URL('../src/library.ts',import.meta.url),'utf8')

test('Review, Cancel and Download are action buttons, independent of the repository form',()=>{
  for(const name of ['confirm','back','fetch','scan','dismiss','save']){
    const controls = [...source.matchAll(new RegExp('<button [^>]*data-'+name+'[^>]*>', 'g'))]
    assert.ok(controls.length)
    for(const [button] of controls)assert.match(button,/type="button"/)
  }
  assert.match(source,/<button type="submit" [^>]*>Save source/)
})
test('Only the explicit confirmation branch can request installation',()=>{
  assert.equal(source.match(/'install_channel'/g)?.length,1)
  const start=source.indexOf('async function confirmAction')
  const end=source.indexOf('export async function prepareLibrary')
  assert.match(source.slice(start,end),/'install_channel',\{id,version,sha256\}/)
  assert.match(source,/if\('confirm' in d&&prompt\)\{await confirmAction\(prompt\)/)
  assert.match(source,/checkAtStartup\(\):void\{void scan\(\)\}/)
})

