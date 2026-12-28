import {createPrivateKey,createPublicKey,sign,verify,createHash} from 'node:crypto'
import {readFile, writeFile} from 'node:fs/promises'
import {join,resolve} from 'node:path'
import {pathToFileURL} from 'node:url'

export function signNotes(key,tag,files,notes){
 if(key.asymmetricKeyType!=='ed25519'||!/^v\d+\.\d+\.\d+$/.test(tag))throw Error('Нужны ключ Ed25519 и тег vX.Y.Z')
 const clean=notes.split(/\r?\n/).filter(line=>!line.trim().startsWith('<!-- ABI-ED25519 ')).join('\n').trimEnd()
 const lines=files.map(({name,bytes})=>{
   const hash=createHash('sha256').update(bytes).digest('hex')
   const record=Buffer.from(['AbiLauncher/update/v1',tag,name,hash].join('\n'))
   const signature=sign(null,record,key)
   if(!verify(null,record,createPublicKey(key),signature)) throw Error('Ошибка проверки подписи')
   return '<!-- ABI-ED25519 '+name+' '+signature.toString('hex')+' -->'
 })
 return [clean,'',...lines,''].join('\n')
}
if(process.argv[1] && import.meta.url===pathToFileURL(resolve(process.argv[1])).href){
 const tag=process.argv[2]
 if(!/^v\d+\.\d+\.\d+$/.test(tag)||!process.env.ABI_UPDATE_KEY_FILE)throw Error('Укажите тег и ABI_UPDATE_KEY_FILE')
 const dir=join('release',tag)
 const key=createPrivateKey({key:await readFile(process.env.ABI_UPDATE_KEY_FILE),type:'pkcs8',format:'der'})
 const names=['AbiLauncher.exe','AbiLauncher-linux-x86_64.AppImage']
 const files=await Promise.all(names.map(async name=>({name,bytes:await readFile(join(dir,name))})))
 const result=signNotes(key,tag,files,await readFile(join(dir,'notes.md'),'utf8'))
 const publicHex=Buffer.from(createPublicKey(key).export({format:'jwk'}).x,'base64url').toString('hex')
 if(publicHex!==process.env.ABI_UPDATE_PUBLIC_KEY?.trim())throw Error('Задайте соответствующий ABI_UPDATE_PUBLIC_KEY. Открытый ключ '+publicHex)
 await writeFile(join(dir,'notes.signed.md'),result)
 console.log('Подписи проверены. Сохранено notes.signed.md')
}