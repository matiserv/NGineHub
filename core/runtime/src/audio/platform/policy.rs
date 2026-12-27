use super::*;
use windows::core::{HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR, interface};

/// Windows nie ma do tego publicznego API. Tego interfejsu używa panel dźwięku
/// i wszystkie przełączniki urządzeń od czasów Windows 7.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self) -> HRESULT;
    fn get_device_format(&self) -> HRESULT;
    fn reset_device_format(&self) -> HRESULT;
    fn set_device_format(&self) -> HRESULT;
    fn get_processing_period(&self) -> HRESULT;
    fn set_processing_period(&self) -> HRESULT;
    fn get_share_mode(&self) -> HRESULT;
    fn set_share_mode(&self) -> HRESULT;
    fn get_property_value(&self) -> HRESULT;
    fn set_property_value(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

pub fn set_default(id: &str, role: ERole) -> windows::core::Result<()> {
    let id = HSTRING::from(id);
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        policy
            .set_default_endpoint(PCWSTR(id.as_ptr()), role)
            .ok()?;
    }
    Ok(())
}
