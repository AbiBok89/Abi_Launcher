import {test} from 'node:test'
import assert from 'node:assert/strict'
import {generateKeyPairSync,createHash,verify} from 'node:crypto'
import {signNotes} from './sign-release.mjs'
import {verifiedAssets} from './release-review.mjs'
test('Оба файла черновика должны совпасть с подписями',()=>{
 const pair=generateKeyPairSync('ed25519')
 const key=Buffer.from(pair.publicKey.export({format:'jwk'}).x,'base64url').toString('hex')
 const files=['AbiLauncher.exe','AbiLauncher-linux-x86_64.AppImage'].map(name=>({name,bytes:Buffer.from(name)}))
 const tagName='v0.8.0'
 const body=signNotes(pair.privateKey,tagName,files,'Тест')
 const assets=files.map(({name,bytes})=>({name,size:bytes.length,digest:'sha256:'+createHash('sha256').update(bytes).digest('hex')}))
 const draft={tagName,body,assets}
 assert.equal(verifiedAssets(draft,key).length,2)
 assert.throws(()=>verifiedAssets(draft))
 assert.throws(()=>verifiedAssets({...draft,body:''},key))
 assert.throws(()=>verifiedAssets({...draft,tagName:'v0.8.1'},key))
 assets[1].digest=assets[0].digest
 assert.throws(()=>verifiedAssets(draft,key))
})
test('Подпись связывает имя, версию и SHA-256',()=>{
 const {privateKey,publicKey}=generateKeyPairSync('ed25519')
 const files=[{name:'AbiLauncher.exe',bytes:Buffer.from('test')}]
 const note=signNotes(privateKey,'v0.8.0',files,'example')
 const sig=Buffer.from(note.match(/exe ([a-f0-9]+)/)[1],'hex')
 const hash=createHash('sha256').update('test').digest('hex')
 const msg=tag=>Buffer.from('AbiLauncher/update/v1\n'+tag+'\nAbiLauncher.exe\n'+hash)
 assert.equal(verify(null,msg('v0.8.0'),publicKey,sig),true)
 assert.equal(verify(null,msg('v0.8.1'),publicKey,sig),false)
 assert.equal(signNotes(privateKey,'v0.8.0',files,note),note)
})
