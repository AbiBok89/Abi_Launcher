import {test} from 'node:test'
import assert from 'node:assert/strict'
import {assets,findings} from './release-review.mjs'
const hash='a'.repeat(64)
test('проверяем только два согласованных файла с SHA-256',()=>{
  const files=['AbiLauncher.exe','AbiLauncher-linux-x86_64.AppImage'].map(name=>({name,digest:'sha256:'+hash,size:10}))
  assert.equal(assets({assets:files}).length,2)
  assert.throws(()=>assets({assets:[...files,files[0]]}))
  assert.throws(()=>assets({assets:files.slice(1)}))
})
test('чужой хеш и незавершённые проверки не считаются чистыми',()=>{
  const data={attributes:{sha256:hash,last_analysis_results:{engine:{category:'suspicious',result:'example'}}}}
  assert.throws(()=>findings({data},hash))
  data.attributes.last_analysis_stats={undetected:20}
  assert.throws(()=>findings({data},'b'.repeat(64)))
  assert.throws(()=>findings({data},hash))
  data.attributes.last_analysis_stats={undetected:1,suspicious:1,malicious:0}
  data.attributes.last_analysis_results.second={category:'undetected'}
  assert.equal(findings({data},hash).length,1)
  data.attributes.last_analysis_results={}
  assert.throws(()=>findings({data},hash))
})
