import assert from 'node:assert/strict'
import test from 'node:test'
import { overviewValues } from '../src/horizon.ts'
import { matchesProfile,profiles } from '../src/profiles.ts'

const label = v => ({dlss:'DLSS',quality:'Quality',off:'Off','2x':'2×',default:'Auto'})[v] ?? v
const tuned={preset:'1.1 tuned',resolution:'2560x1440',upscaler:'dlss',mode:'quality',frames:'2x'}
test('Home shows real graphics values, including disabled and native modes',()=>{
  assert.deepEqual(overviewValues(tuned,label),['1.1 tuned','2560 × 1440','DLSS Quality','2×'])
  assert.deepEqual(overviewValues({...tuned,upscaler:'off',frames:'default',resolution:'default',preset:'Series X'},label),
    ['Series X','Auto','TAAU','Off'])
  assert.equal(overviewValues({...tuned,mode:'native'},label)[2],'DLAA')
  assert.equal(overviewValues({...tuned,mode:'Ultra Quality'},label)[2],'DLSS Ultra Quality')
})
test('A custom upscaling mode prevents the tuned badge being shown',()=>{
  const settings={...profiles.tuned.options,upscaler_mode:'ultra quality'}
  assert.equal(Object.keys(profiles).some(id=>matchesProfile(id,k=>settings[k])),false)
})

