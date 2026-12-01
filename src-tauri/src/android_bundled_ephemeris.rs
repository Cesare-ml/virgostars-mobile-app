//! Install Android APK assets into app-private storage on first use.
use jni::objects::{JObject,JValue};
use sha2::{Digest,Sha256};
use std::{fs::{self,File,OpenOptions},io::{Read,Write},path::{Path,PathBuf},sync::Mutex};

struct Asset {name:&'static str,target:&'static str,size:u64,sha:&'static str}
const ASSETS:&[Asset]=&[
    Asset{name:"ephemeris/de441-slice.eph",target:"de441-slice.eph",size:111662384,sha:"72ee04b5ee048320ae3198f9f70d02e03aef2229260ade0bc2404efe7a744f32"},
    Asset{name:"ephemeris/chiron.bsp",target:"chiron.bsp",size:3694592,sha:"3bf6d28397afd4fdda6634cfc3d0601cdf0ff7a945f08028b4a440820cf73ace"},
    Asset{name:"ephemeris/fixed-stars.json",target:"fixed-stars.json",size:262286,sha:"881ce958493da40453ccba9718394b225c1007f2ac10aed834a416f65b6a87b9"},
    Asset{name:"ephemeris/usno/deltat.data",target:"usno/deltat.data",size:13545,sha:"7396fcfdad33856b5242f288887678d75f3803494fa79394bc02f37eb99efc1e"},
    Asset{name:"ephemeris/usno/historic_deltat.data",target:"usno/historic_deltat.data",size:30345,sha:"9f43514119060601a00624a5d9287a91b0b1f5e12bec5209bbabda90b392b70b"},
    Asset{name:"ephemeris/usno/deltat.preds",target:"usno/deltat.preds",size:1483,sha:"5d864fddd30b2c64d2a86d3debbb25604eb5de44370c96bccf2abd5463f3db08"},
    Asset{name:"ephemeris/events.vseph-p0",target:"synods-imported.vseph-p0",size:4143385,sha:"c7746927f9132aea8fc338524d4bc6927010229e1589ff6f1bff5e4f8f6d8c2e"},
];
static READY:Mutex<Option<PathBuf>>=Mutex::new(None);

fn valid(path:&Path,asset:&Asset)->bool {
    let Ok(mut file)=File::open(path) else{return false};
    if file.metadata().map(|m|m.len()).ok()!=Some(asset.size) {return false;}
    let mut hash=Sha256::new();let mut buf=[0u8;65536];
    loop {match file.read(&mut buf) {Ok(0)=>break,Ok(n)=>hash.update(&buf[..n]),Err(_)=>return false}}
    format!("{:x}",hash.finalize())==asset.sha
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
            let buffer=env.new_byte_array(65536)?;let mut bytes=vec![0i8;65536];
            let copied=(||->jni::errors::Result<()>{loop {
                let n=env.call_method(&stream,"read","([B)I",&[JValue::Object(buffer.as_ref())])?.i()?;
                if n<0 {break;} if n==0 {return Err(jni::errors::Error::NullPtr("empty asset read"));}
                env.get_byte_array_region(&buffer,0,&mut bytes[..n as usize])?;
                let unsigned:Vec<u8>=bytes[..n as usize].iter().map(|v|*v as u8).collect();
                file.write_all(&unsigned).map_err(|_|jni::errors::Error::NullPtr("asset write"))?;
            } Ok(())})();
            let close=env.call_method(&stream,"close","()V",&[]);copied?;close?;Ok(())
        });
        let success=result.is_ok() && file.sync_all().is_ok();drop(file);
        if !success || !valid(&staging,asset) {let _=fs::remove_file(&staging);return Err(());}
        fs::rename(&staging,&target).map_err(|_|())?;
    }
    *ready=Some(root.clone());Ok(root)
}
