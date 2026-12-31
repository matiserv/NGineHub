use ngine_ui::Integration;

pub const INTEGRATIONS: &[Integration] = &[
    #[cfg(windows)]
    steelngine::INTEGRATION,
    #[cfg(windows)]
    hyperngine::INTEGRATION,
    #[cfg(windows)]
    lifengine::INTEGRATION,
    gigabyte::INTEGRATION,
    gainward::INTEGRATION,
    razer::INTEGRATION,
    nubi::INTEGRATION,
    dark::INTEGRATION,
    genesis::INTEGRATION,
    asus::INTEGRATION,
    #[cfg(windows)]
    corsair::INTEGRATION,
    #[cfg(windows)]
    network::INTEGRATION,
    #[cfg(windows)]
    wooting::INTEGRATION,
    via::INTEGRATION,
    #[cfg(windows)]
    roccat::INTEGRATION,
    endorfy::INTEGRATION,
    coolermaster::INTEGRATION,
    msi::INTEGRATION,
    aim::INTEGRATION,
    padngine::INTEGRATION,
    rgbngine::INTEGRATION,
    #[cfg(windows)]
    ngine_ui::extensions::INTEGRATION,
    #[cfg(windows)]
    ngine_ui::WINDOWS_LIGHTING,
];
