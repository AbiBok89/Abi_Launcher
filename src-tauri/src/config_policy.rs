//! Same on-disk contract in AbiLauncher and AbiPublisher.
use serde::{Deserialize,Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub mode:String,
    #[serde(default)]
    pub keys:Vec<String>,
}

pub fn configurable(path:&str)->bool{
    let low=path.to_ascii_lowercase();
    (low.starts_with("config/") || low=="tacz/tacz-pre.toml") &&
    !low.contains("..") && !low.contains(['\\',':']) &&
    matches!(low.rsplit('.').next(),Some("json"|"json5"|"toml"|"yaml"|"yml"|"cfg"|"snbt"|"txt"|"properties"))
}
pub fn validate(path:&str,p:&Policy)->Result<(),String>{
    let ext=path.rsplit('.').next().unwrap_or("");
    if !configurable(path) || !matches!(p.mode.as_str(),"initial"|"mandatory"|"merge"|"exclude"){
        return Err(format!("Недопустимое правило для {path}"))
    }
    if p.mode=="merge" && (!matches!(ext,"toml"|"json"|"yaml"|"yml"|"properties") ||
        p.keys.is_empty() || p.keys.len()>128 ||
        p.keys.iter().any(|k|k.len()>200 || k.split('.').any(|part|part.trim().is_empty()) ||
        p.keys.iter().any(|other|other.starts_with(&format!("{k}."))))) {
        return Err(format!("{path}: задайте независимые ключи для JSON, TOML, плоского YAML или properties"))
    }
    Ok(())
}
const INVALID:&str="Не удалось безопасно объединить конфигурацию. Исходный файл сохранён.";
fn flat(text:&str, sep:char)->Result<BTreeMap<String,String>,String>{
    let mut m=BTreeMap::new();
    for line in text.lines(){
        let t=line.trim();
        if t.is_empty() || t.starts_with('#') || (sep=='='&&t.starts_with('!')) {continue}
        let (key,value)=line.split_once(sep).ok_or(INVALID)?;
        let key=key.trim_end();
        if key.is_empty()||!key.chars().all(|c|c.is_alphanumeric()||".-_".contains(c))||value.ends_with('\\'){return Err(INVALID.into())}
        let val=if sep==':' {
            let v=value.split('#').next().unwrap_or("").trim();
            if v.is_empty() || !v.chars().all(|c|c.is_alphanumeric()||" .+-_".contains(c)){return Err(INVALID.into())}
            v
        }else{value.trim_start()};
        if m.insert(key.to_owned(),val.to_owned()).is_some(){return Err(INVALID.into())}
    }
    Ok(m)
}
pub fn normalized(path:&str,text:&str)->Option<Value>{
    match path.rsplit('.').next()? {
        "json"=>serde_json::from_str(text).ok(),
        "toml"=>toml::from_str::<toml::Value>(text).ok().and_then(|v|serde_json::to_value(v).ok()),
        "yml"|"yaml"|"properties"=>serde_json::to_value(flat(text,if path.ends_with(".properties"){'='}else{':'}).ok()?).ok(),
        _=>None,
    }
}
pub fn merge(path:&str,p:&Policy,local:&str,remote:&str)->Result<String,String>{
    validate(path,p)?;
    if p.mode!="merge" || local.len()>2*1024*1024 || remote.len()>2*1024*1024 {return Err(INVALID.into())}
    if path.ends_with(".toml"){
        use toml_edit::{DocumentMut,Item,Table};
        let mut dest=local.parse::<DocumentMut>().map_err(|_|INVALID)?;
        let src=remote.parse::<DocumentMut>().map_err(|_|INVALID)?;
        for k in &p.keys{
            let mut to=dest.as_table_mut();
            let mut from=src.as_table();
            let mut parts=k.split('.').peekable();
            while let Some(part)=parts.next(){
                let item=from.get(part).ok_or_else(||format!("В шаблоне отсутствует {k}"))?;
                if parts.peek().is_none(){
                    let mut v=item.as_value().ok_or(INVALID)?.clone();
                    if let Some(old)=to.get(part){
                        *v.decor_mut()=old.as_value().ok_or(INVALID)?.decor().clone();
                    }
                    to.insert(part,Item::Value(v));break
                }
                from=item.as_table().ok_or(INVALID)?;
                if !to.contains_key(part){to.insert(part,Item::Table(Table::new()));}
                to=to.get_mut(part).and_then(Item::as_table_mut).ok_or(INVALID)?;
            }
        }
        let output=dest.to_string();
        output.parse::<DocumentMut>().map_err(|_|INVALID)?;
        return Ok(output)
    }
    if path.ends_with(".json"){
        let mut dest=normalized(path,local).ok_or(INVALID)?;
        let src=normalized(path,remote).ok_or(INVALID)?;
        for key in &p.keys{
            let mut to=&mut dest;
            let mut from=&src;
            let mut parts=key.split('.').peekable();
            while let Some(k)=parts.next(){
                from=from.get(k).ok_or_else(||format!("В шаблоне отсутствует {key}"))?;
                let obj=to.as_object_mut().ok_or(INVALID)?;
                if parts.peek().is_none(){obj.insert(k.into(),from.clone());break}
                to=obj.entry(k.to_string()).or_insert_with(||serde_json::json!({}));
            }
        }
        return serde_json::to_string_pretty(&dest).map_err(|_|INVALID.into())
    }
    let sep=if path.ends_with(".properties"){'='}else{':'};
    let mut change=BTreeMap::new();
    let src=flat(remote,sep)?;
    flat(local,sep)?;
    for k in &p.keys {change.insert(k.clone(),src.get(k).ok_or_else(||format!("В шаблоне отсутствует {k}"))?.clone());}
    let mut out=String::new();
    for line in local.lines(){
        if let Some((key,val))=line.split_once(sep){
            if let Some(value)=change.remove(key.trim_end()){
                let comment=if sep==':' {val.split_once('#').map(|(_,c)|format!(" #{c}")).unwrap_or_default()}else{String::new()};
                out.push_str(&format!("{key}{sep} {value}{comment}\n")); continue
            }
        }
        out.push_str(line); out.push('\n');
    }
    for (key,value) in change {out.push_str(&format!("{key}{sep} {value}\n"))}
    if local.contains("\r\n"){out=out.replace('\n',"\r\n")}
    Ok(out)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn selected_keys_only(){
        let mut p=Policy{mode:"merge".into(),keys:vec!["ui.scale".into()]};
        let t=merge("config/a.toml",&p,"[ui]\nscale = 1 # player\nlang = 'ru'","[ui]\nscale=2\nlang='en'").unwrap();
        assert!(t.contains("# player")&&t.contains("'ru'")&&t.contains("2"));
        let j=merge("config/a.json",&p,r#"{"ui":{"lang":"ru"}}"#,r#"{"ui":{"scale":2}}"#).unwrap();
        assert!(j.contains("ru")&&j.contains("2"));
        p.keys=vec!["scale".into()];
        assert_eq!(merge("config/a.yml",&p,"scale: 1 # x\nlang: ru","scale: 2").unwrap(),"scale: 2 # x\nlang: ru\n");
        assert!(merge("config/a.yml",&p,"scale:\n  sub: x","scale: 2").is_err());
        assert!(merge("mods/a.jar",&p,"","").is_err());
    }
}
