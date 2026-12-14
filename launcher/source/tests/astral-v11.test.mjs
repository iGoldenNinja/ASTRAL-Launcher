import assert from 'node:assert/strict'
import test from 'node:test'
import {updateFrameMetrics} from '../src/frameMetrics.ts'
import {profiles,matchesProfile} from '../src/profiles.ts'
test('Base rate and pacing use the same complete window',()=>{
  const m={}
  assert.ok(updateFrameMetrics(m,'times between presents over 200 frames: shortest 10.3 ms, median 23.0, 95th percentile 35.5, 99th 39.9, longest 75.1; change from one to the next: median 1.5 ms, 95th percentile 7.4, largest 13.0; total interval 5000000 us'))
  assert.deepEqual([m.fps,m.frameMs,m.p95Ms],[40,25,35.5])
  assert.equal(updateFrameMetrics(m,'60.0 fps, 16.7 ms/frame'),false)
  assert.equal(m.p95Ms,35.5)
  assert.ok(updateFrameMetrics(m,'times between presents over 201 frames: total interval 5011234 us'))
  assert.equal(m.p95Ms,null)
})
test('Restoring a preset reverses all tuned options without changing saves',()=>{
  const changes={...profiles.tuned.options}
  const get=k=>changes[k]
  assert.ok(matchesProfile('tuned',get))
  assert.ok(!matchesProfile('__proto__',get))
  assert.deepEqual(Object.keys(changes).sort(),Object.keys(profiles.original.options).sort())
  assert.ok(!matchesProfile('original',get))
  Object.assign(changes,profiles.original.options)
  assert.ok(matchesProfile('original',get))
  assert.ok(!matchesProfile('tuned',get))
  assert.ok(!Object.keys(changes).some(k=>/path|save|data/i.test(k)))
})

test('Both 1.1 presets restore every performance field and preserve custom adjustments',()=>{
  for(const id of ['quality','tuned']) {
    const o={...profiles[id].options}
    assert.deepEqual(Object.keys(o).sort(),Object.keys(profiles.original.options).sort())
    assert.ok(matchesProfile(id,k=>o[k]))
    assert.equal(o.upscaler_mode,'quality')
    assert.equal(o.frame_generation,'2x')
    o.frame_generation='3x'
    assert.ok(!matchesProfile(id,k=>o[k]))
  }
})
