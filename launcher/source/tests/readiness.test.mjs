import test from 'node:test'
import assert from 'node:assert/strict'
import {assessHardware, readinessCard} from '../src/readiness.ts'

const gb = n => n * 2 ** 30
const ratings = input => assessHardware(input).grades.map(g => g.grade)
const high = {
  gpu: 'NVIDIA GeForce RTX 5080', vramBytes: gb(16),
  cpu: 'AMD Ryzen 9 5900X 12-Core Processor    ', cpuV3: true, ramBytes: gb(64),
}

test('reports three independent grades and compact names for the target PC', () => {
  assert.deepEqual(ratings(high), ['Excellent','Very Good','Excellent'])
  assert.deepEqual(assessHardware(high).grades.map(g=>g.model), ['RTX 5080','Ryzen 9 5900X','64 GB'])
  assert.deepEqual(ratings({gpu: 'RTX 5080', cpu: '9 5900X', ramBytes: gb(64)}), ratings(high))
})

test('rates RTX 2060 Super and a Ryzen 7 2700 with 16 GB without blocking Play', () => {
  const info = {gpu: 'NVIDIA GeForce RTX 2060 SUPER', cpu: 'AMD Ryzen 7 2700 Eight-Core Processor', ramBytes: gb(16)}
  assert.deepEqual(ratings(info), ['Fair','Poor','Poor'])
  assert.deepEqual(ratings({gpu: 'RTX 2060 Super', cpu: '7 2700', ramBytes: gb(16)}), ratings(info))
  assert.match(assessHardware(info).note, /Series S/)
  assert.doesNotMatch(readinessCard(info), /disabled|data-action=/)
})

test('flags GTX 1070 Ti, fifth generation Core i5 and 8 GB', () => {
  for (const gpu of ['1070ti','GTX 1070Ti','NVIDIA GeForce GTX 1070 Ti']) {
    assert.deepEqual(ratings({gpu, cpu:'Intel(R) Core(TM) i5-5500 CPU @ 2.0GHz', ramBytes:gb(8)}), Array(3).fill('Not compatible'))
  }
  assert.equal(ratings({cpu:'Intel i5 5500'})[1], 'Not compatible')
  assert.equal(ratings({cpu:'AMD Ryzen 5 5500'})[1], 'Good')
})

test('a detected feature failure overrides a CPU model and never changes the GPU rating', () => {
  assert.deepEqual(ratings({...high, cpuV3:false}), ['Excellent','Not compatible','Excellent'])
  assert.match(assessHardware({...high, cpuV3:false}).note, /x86-64-v3/)
  assert.equal(ratings({cpu:'13th Gen Intel(R) Core(TM) i7-13700K'})[1], 'Very Good')
})

test('rates unverified vendors, workstations and missing values conservatively', () => {
  for (const info of [null, undefined, {}, {gpu:'Intel Arc', ramBytes:NaN}, {gpu:'NVIDIA RTX 5000 Ada', cpu:'Unknown', ramBytes:0}]) {
    assert.deepEqual(ratings(info), Array(3).fill('Unknown'))
  }
  const amd = {gpu:'AMD Radeon RX 7800 XT'}
  assert.equal(ratings(amd)[0], 'Unknown')
  assert.match(assessHardware(amd).note, /experimental/)
  assert.equal(ratings({gpu:'NVIDIA GeForce RTX 5080 Laptop GPU'})[0], 'Good')
  assert.equal(ratings({...high, vramBytes:gb(6)})[0], 'Fair')
})

test('RX 9070 XT has a local hardware estimate and retains the experimental Radeon warning', () => {
  const logged = {...high, gpu:'AMD Radeon RX 9070 XT', vendorId:0x1002, vramBytes:16191 * 2 ** 20}
  for (const gpu of [logged.gpu, 'AMD Radeon(TM) RX9070XT', 'radeon  rx 9070xt', 'RX 9070 XT']) {
    const info = {...logged, gpu}
    const {grades, note} = assessHardware(info)
    assert.deepEqual(grades[0], {label:'GPU', model:'Radeon RX 9070 XT', grade:'Very Good'})
    assert.match(note, /experimental.*FSR/)
    assert.match(readinessCard(info), /Radeon RX 9070 XT<\/bdi><\/dd>\s*<dd class="readiness-grade" data-tone="strong">Very Good/)
  }
  assert.equal(ratings({...logged, vramBytes:gb(8)})[0], 'Good')
  assert.equal(ratings({...logged, vramBytes:gb(6)})[0], 'Fair')
  assert.equal(ratings({...logged, vramBytes:gb(4)})[0], 'Poor')
  assert.equal(ratings({...logged, vramBytes:null})[0], 'Good')
  assert.equal(ratings({...logged, vendorId:0x10de})[0], 'Unknown')
  for (const gpu of ['Radeon RX 9700 XT', 'Radeon RX 9070', 'Radeon RX 9070 XTX', 'Radeon Pro RX 9070 XT']) {
    assert.equal(ratings({...logged, gpu})[0], 'Unknown')
  }
})

test('accounts for fractional available RAM and escapes outside hardware labels', () => {
  assert.equal(ratings({ramBytes:gb(15.8)})[2], 'Poor')
  assert.equal(ratings({ramBytes:gb(31.9)})[2], 'Good')
  const output = readinessCard({cpu:'</bdi><script>bad</script>',gpu:'<img onerror=bad>&'})
  assert.doesNotMatch(output, /<script|<img/)
  assert.match(output, /&lt;img onerror=bad&gt;&amp;/)
  assert.match(output, /Checked locally/)
})
