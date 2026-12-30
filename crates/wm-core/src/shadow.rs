//! A snapshot of a disk (Volume Shadow Copy): the image is taken of it while the computer goes on being used.
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE, WbemLocator};
use windows::core::{BSTR, HSTRING, w};

use crate::fail::{Fail, Res, os};
use crate::iso::Com;

/// `\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3`, and the name it is deleted by.
#[derive(Debug, Clone, PartialEq)]
pub struct Shadow {
    pub id: String,
    pub device: String,
}

fn services() -> Res<IWbemServices> {
    // SAFETY: COM is started by the callers; the strings live until the calls return.
    unsafe {
        let l: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).map_err(os("shadow"))?;
        let s = l.ConnectServer(&BSTR::from(r"ROOT\CIMV2"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None).map_err(os("shadow"))?;
        CoSetProxyBlanket(&s, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).map_err(os("shadow"))?;
        Ok(s)
    }
}

fn value(o: &IWbemClassObject, name: &str) -> Option<VARIANT> {
    let mut v = VARIANT::default();
    // SAFETY: a string and a variant of ours.
    unsafe { o.Get(&HSTRING::from(name), 0, &mut v, None, None) }.ok()?;
    Some(v)
}

fn word(o: &IWbemClassObject, name: &str) -> Option<String> {
    BSTR::try_from(&value(o, name)?).ok().map(|b| b.to_string())
}

fn ask(s: &IWbemServices, query: &str) -> Res<Vec<IWbemClassObject>> {
    let mut all = Vec::new();
    // SAFETY: the strings live until the call returns; one object at a time.
    unsafe {
        let flags = WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0);
        let e = s.ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), flags, None).map_err(os("shadow"))?;
        loop {
            let mut one = [None];
            let mut n = 0;
            if e.Next(WBEM_INFINITE, &mut one, &mut n).is_err() || n == 0 {
                return Ok(all);
            }
            all.extend(one[0].take());
        }
    }
}

/// `volume`: `C:\`. It stays until `delete`: put `Undo::Shadow` on the list right away.
pub fn create(volume: &str) -> Res<Shadow> {
    let _com = Com::start();
    let s = services()?;
    // SAFETY: the usual way to call a WMI method: the class says what its call looks like, we fill it in.
    unsafe {
        let class_name = BSTR::from("Win32_ShadowCopy");
        let mut class = None;
        s.GetObject(&class_name, Default::default(), None, Some(&mut class), None).map_err(os("shadow"))?;
        let class = class.ok_or(Fail::key("shadow"))?;
        let mut call = None;
        class.GetMethod(w!("Create"), 0, &mut call, std::ptr::null_mut()).map_err(os("shadow"))?;
        let args = call.ok_or(Fail::key("shadow"))?.SpawnInstance(0).map_err(os("shadow"))?;
        for (name, v) in [("Volume", volume), ("Context", "ClientAccessible")] {
            args.Put(&HSTRING::from(name), 0, &VARIANT::from(BSTR::from(v)), 0).map_err(os("shadow"))?;
        }
        let mut answer = None;
        s.ExecMethod(&class_name, &BSTR::from("Create"), Default::default(), None, &args, Some(&mut answer), None).map_err(os("shadow"))?;
        let answer = answer.ok_or(Fail::key("shadow"))?;
        let code = value(&answer, "ReturnValue").and_then(|v| i32::try_from(&v).ok()).unwrap_or(-1);
        if code != 0 {
            return Err(Fail::about("shadow", code));
        }
        let id = word(&answer, "ShadowID").ok_or(Fail::key("shadow"))?;
        let found = ask(&s, &format!("SELECT DeviceObject FROM Win32_ShadowCopy WHERE ID='{id}'"));
        match found.ok().and_then(|l| word(l.first()?, "DeviceObject")) {
            Some(device) => Ok(Shadow { id, device }),
            None => {
                let _ = delete(&id);
                Err(Fail::key("shadow"))
            }
        }
    }
}

/// `id` comes from `create` or the undo list (which lets only such ids through).
pub fn delete(id: &str) -> Res<()> {
    let _com = Com::start();
    let s = services()?;
    for o in ask(&s, &format!("SELECT * FROM Win32_ShadowCopy WHERE ID='{id}'"))? {
        if let Some(path) = word(&o, "__PATH") {
            // SAFETY: a string that lives until the call returns.
            unsafe { s.DeleteInstance(&BSTR::from(path), Default::default(), None, None) }.map_err(os("shadow"))?;
        }
    }
    Ok(())
}
