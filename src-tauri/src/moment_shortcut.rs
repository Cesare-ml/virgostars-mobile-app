//! Bounded queue of user-initiated shortcut instants. No place is inferred.
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MomentCapture { id: String, epoch_ms: i64 }

fn valid_id(id: &str) -> bool {
    let bytes=id.as_bytes();
    bytes.len()==36 && bytes.iter().enumerate().all(|(i,b)| match i {
        8|13|18|23=>*b==b'-',
        _=>b.is_ascii_digit() || (b'a'..=b'f').contains(b),
    })
}
fn path_for(folder:&Path,id:&str)->Result<std::path::PathBuf,()> {
    if !valid_id(id) {return Err(());}
    Ok(folder.join(format!("moment-{id}.event")))
}
fn peek(folder:&Path,decrypt:impl Fn(&str,&[u8])->Result<i64,()>)->Result<Option<MomentCapture>,()> {
    let entries=match fs::read_dir(folder) {
        Ok(entries)=>entries,
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Err(_)=>return Err(()),
    };
    let mut oldest:Option<MomentCapture>=None;
    for (count,entry) in entries.enumerate() {
        if count>=64 {return Err(());}
        let entry=entry.map_err(|_|())?;
        let name=entry.file_name();let Some(name)=name.to_str() else {continue};
        let Some(id)=name.strip_prefix("moment-").and_then(|s|s.strip_suffix(".event")) else {continue};
        if !valid_id(id) {continue;}
        let info=fs::symlink_metadata(entry.path()).map_err(|_|())?;
        if !info.is_file() || info.len()==0 || info.len()>128 {return Err(());}
        let mut value=Vec::new();
        fs::File::open(entry.path()).map_err(|_|())?.take(129).read_to_end(&mut value).map_err(|_|())?;
        if value.len()>128 {return Err(());}
        let epoch_ms=decrypt(id,&value)?;
        if !(946684800000..=4102444800000).contains(&epoch_ms) {return Err(());}
        if oldest.as_ref().is_none_or(|prior|epoch_ms<prior.epoch_ms) {
            oldest=Some(MomentCapture{id:id.to_owned(),epoch_ms});
        }
    }
    Ok(oldest)
}
fn acknowledge(folder:&Path,id:&str)->Result<(),()> {
    let path=path_for(folder,id)?;
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>return Ok(()),
        Err(_)=>return Err(()),
        Ok(meta) if !meta.is_file()=>return Err(()),
        Ok(_)=>(),
    }
    fs::remove_file(path).map_err(|_|())
}

#[cfg(all(target_os="android",feature="archive-mobile"))]
fn folder()->Result<std::path::PathBuf,&'static str> {
    crate::android_archive::no_backup_folder().map(|p|p.join("moment-shortcuts-v1")).map_err(|_|"unavailable")
}
#[cfg(all(target_os="android",feature="archive-mobile"))]
#[tauri::command]
pub fn moment_shortcut_peek()->Result<Option<MomentCapture>,&'static str> {
    peek(&folder()?,decrypt_android).map_err(|_|"unavailable")
}
#[cfg(all(target_os="android",feature="archive-mobile"))]
fn decrypt_android(id:&str,sealed:&[u8])->Result<i64,()> {
    use jni::objects::{JClass,JObject,JValue};
    crate::android_archive::with_jni(|env| {
        let application=unsafe {JObject::from_raw(ndk_context::android_context().context().cast())};
        let loader=env.call_method(&application,"getClassLoader","()Ljava/lang/ClassLoader;",&[])?.l()?;
        let name=env.new_string("it.virgostars.mobile.MomentShortcutActivity")?;
        let class=JClass::from(env.call_method(&loader,"loadClass","(Ljava/lang/String;)Ljava/lang/Class;",&[JValue::Object(name.as_ref())])?.l()?);
        let id=env.new_string(id)?;let bytes=env.byte_array_from_slice(sealed)?;
        env.call_static_method(class,"decryptMoment","(Ljava/lang/String;[B)J",&[JValue::Object(id.as_ref()),JValue::Object(bytes.as_ref())])?.j()
    }).map_err(|_|())
}
#[cfg(all(target_os="android",feature="archive-mobile"))]
#[tauri::command]
pub fn moment_shortcut_ack(id:String)->Result<(),&'static str> {
    acknowledge(&folder()?,&id).map_err(|_|"unavailable")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_capture_is_retained_until_its_own_acknowledgement() {
        let root=std::env::temp_dir().join(format!("vs-moment-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let a="aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";let b="bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        fs::write(path_for(&root,a).unwrap(),"1700000000200").unwrap();
        fs::write(path_for(&root,b).unwrap(),"1700000000100").unwrap();
        let decrypt=|_:&str,bytes:&[u8]|std::str::from_utf8(bytes).map_err(|_|())?.parse::<i64>().map_err(|_|());
        assert_eq!(peek(&root,decrypt).unwrap().unwrap().id,b);
        assert_eq!(peek(&root,decrypt).unwrap().unwrap().epoch_ms,1700000000100);
        assert!(acknowledge(&root,"../secret").is_err());
        acknowledge(&root,b).unwrap();assert_eq!(peek(&root,decrypt).unwrap().unwrap().id,a);
        acknowledge(&root,a).unwrap();assert!(peek(&root,decrypt).unwrap().is_none());
        fs::remove_dir(&root).unwrap();
    }
}
