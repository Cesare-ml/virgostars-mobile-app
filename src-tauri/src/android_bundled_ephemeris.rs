//! Install Android APK assets into app-private storage on first use.
use jni::objects::{JObject,JValue};
use std::{fs::{self,OpenOptions},io::Write,path::{Path,PathBuf},sync::Mutex};

struct Asset {name:&'static str,target:&'static str,size:u64}
const ASSETS:&[Asset]=&[
    Asset{name:"ephemeris/de441-slice.eph",target:"de441-slice.eph",size:111662384},
    Asset{name:"ephemeris/chiron.bsp",target:"chiron.bsp",size:3694592},
    Asset{name:"ephemeris/fixed-stars.json",target:"fixed-stars.json",size:262286},
    Asset{name:"ephemeris/usno/deltat.data",target:"usno/deltat.data",size:13545},
    Asset{name:"ephemeris/usno/historic_deltat.data",target:"usno/historic_deltat.data",size:30345},
    Asset{name:"ephemeris/usno/deltat.preds",target:"usno/deltat.preds",size:1483},
    Asset{name:"ephemeris/events.vseph-p0",target:"synods-imported.vseph-p0",size:4143385},
];
static READY:Mutex<Option<PathBuf>>=Mutex::new(None);

fn valid(path:&Path,asset:&Asset)->bool {
    fs::symlink_metadata(path).is_ok_and(|metadata|metadata.file_type().is_file() && metadata.len()==asset.size)
}

/// A versioned directory avoids changing or deleting previously imported data.
pub(crate) fn ensure(folder:&Path)->Result<PathBuf,()> {
    let mut ready=READY.lock().map_err(|_|())?;
    let root=folder.join("bundled-ephemeris-v1");
    if ready.as_ref()==Some(&root) {return Ok(root);}
    for asset in ASSETS {
        let target=root.join("ephemeris").join(asset.target);
        if valid(&target,asset) {continue;}
        fs::create_dir_all(target.parent().ok_or(())?).map_err(|_|())?;
        let staging=target.with_extension("asset-part");
        if staging.exists() {fs::remove_file(&staging).map_err(|_|())?;}
        let mut file=OpenOptions::new().write(true).create_new(true).open(&staging).map_err(|_|())?;
        let result=crate::android_archive::with_jni(|env|{
            let activity=unsafe {JObject::from_raw(ndk_context::android_context().context().cast())};
            let assets=env.call_method(&activity,"getAssets","()Landroid/content/res/AssetManager;",&[])?.l()?;
            let name=env.new_string(asset.name)?;
            let stream=env.call_method(&assets,"open","(Ljava/lang/String;)Ljava/io/InputStream;",&[JValue::Object(name.as_ref())])?.l()?;
            let buffer=env.new_byte_array(65536)?;let mut bytes=vec![0i8;65536];let mut unsigned=vec![0u8;65536];
            let copied=(||->jni::errors::Result<()>{loop {
                let n=env.call_method(&stream,"read","([B)I",&[JValue::Object(buffer.as_ref())])?.i()?;
                if n<0 {break;} if n==0 {return Err(jni::errors::Error::NullPtr("empty asset read"));}
                env.get_byte_array_region(&buffer,0,&mut bytes[..n as usize])?;
                for (target,source) in unsigned[..n as usize].iter_mut().zip(&bytes[..n as usize]) {*target=*source as u8;}
                file.write_all(&unsigned[..n as usize]).map_err(|_|jni::errors::Error::NullPtr("asset write"))?;
            } Ok(())})();
            let close=env.call_method(&stream,"close","()V",&[]);copied?;close?;Ok(())
        });
        let success=result.is_ok() && file.sync_all().is_ok();drop(file);
        if !success || !valid(&staging,asset) {let _=fs::remove_file(&staging);return Err(());}
        fs::rename(&staging,&target).map_err(|_|())?;
    }
    *ready=Some(root.clone());Ok(root)
}
