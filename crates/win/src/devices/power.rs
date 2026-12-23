use std::collections::HashMap;
use windows::Win32::Devices::{
    DeviceAndDriverInstallation::{
        DN_DEVICE_DISCONNECTED, DN_STARTED, HDEVINFO, SP_DEVINFO_DATA, SetupDiGetDevicePropertyW,
    },
    Properties::{
        DEVPKEY_Device_ContainerId, DEVPKEY_Device_DevNodeStatus,
        DEVPKEY_DeviceContainer_IsConnected, DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE,
        DEVPROP_TYPE_GUID, DEVPROP_TYPE_UINT32, DEVPROPKEY, DEVPROPTYPE,
    },
};
use windows::core::GUID;

const LINK: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
    pid: 15,
};
const LEVEL: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
type Container = [u8; 16];

fn property<const N: usize>(
    set: HDEVINFO,
    node: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
    expected: DEVPROPTYPE,
) -> Option<[u8; N]> {
    let mut value = [0; N];
    let mut kind = DEVPROPTYPE::default();
    let mut size = 0;
    unsafe {
        SetupDiGetDevicePropertyW(
            set,
            node,
            key,
            &mut kind,
            Some(&mut value),
            Some(&mut size),
            0,
        )
    }
    .ok()?;
    (kind == expected && size as usize == N).then_some(value)
}

pub(super) fn connected(set: HDEVINFO, node: &SP_DEVINFO_DATA) -> Option<bool> {
    if let Some([flag]) = property(set, node, &LINK, DEVPROP_TYPE_BOOLEAN).or_else(|| {
        property(
            set,
            node,
            &DEVPKEY_DeviceContainer_IsConnected,
            DEVPROP_TYPE_BOOLEAN,
        )
    }) {
        return Some(flag != 0);
    }
    let bits = u32::from_le_bytes(property(
        set,
        node,
        &DEVPKEY_Device_DevNodeStatus,
        DEVPROP_TYPE_UINT32,
    )?);
    if bits & DN_DEVICE_DISCONNECTED.0 != 0 {
        Some(false)
    } else if bits & DN_STARTED.0 != 0 {
        Some(true)
    } else {
        None
    }
}

#[derive(Default)]
pub(super) struct Levels(HashMap<Container, Option<u8>>);

impl Levels {
    // Headsets often publish the level on a hands-free profile, separate from the paired device.
    pub fn read(
        &mut self,
        set: HDEVINFO,
        node: &SP_DEVINFO_DATA,
        root: bool,
    ) -> (Option<Container>, Option<u8>) {
        let level =
            property(set, node, &LEVEL, DEVPROP_TYPE_BYTE).and_then(|[v]| (v <= 100).then_some(v));
        if !root && level.is_none() {
            return (None, None);
        }
        let id = property(set, node, &DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID).filter(|id| {
            *id != [0; 16]
                && *id
                    != [
                        0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
                    ]
        });
        if let (Some(id), Some(percent)) = (id, level) {
            self.insert(id, percent);
        }
        (id, level)
    }

    fn insert(&mut self, id: Container, percent: u8) {
        self.0
            .entry(id)
            .and_modify(|old| {
                if *old != Some(percent) {
                    *old = None
                }
            })
            .or_insert(Some(percent));
    }

    pub fn get(&self, id: Option<Container>) -> Option<u8> {
        self.0.get(&id?).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn join_profiles_by_container_but_never_guess_between_conflicting_levels() {
        let mut readings = Levels::default();
        readings.insert([1; 16], 79);
        readings.insert([1; 16], 79);
        assert_eq!(readings.get(Some([1; 16])), Some(79));
        assert_eq!(readings.get(Some([2; 16])), None);
        assert_eq!(readings.get(None), None);
        readings.insert([1; 16], 42);
        assert_eq!(readings.get(Some([1; 16])), None);
    }
}
