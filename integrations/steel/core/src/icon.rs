/// Wariant ikony integracji bez plakietki wyciszenia.
pub fn rgba(size: u32, active: bool) -> Vec<u8> {
    ngine_core::badge::Badge::Steel.rgba(size, active, false)
}
