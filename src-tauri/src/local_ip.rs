use std::net::Ipv4Addr;
use windows_sys::{
    Win32::{
        NetworkManagement::IpHelper::{
            ConvertInterfaceAliasToLuid, FreeMibTable, GetUnicastIpAddressTable,
            MIB_UNICASTIPADDRESS_ROW,
        },
        Networking::WinSock::{AF_INET, IpDadStatePreferred},
    },
    core::w,
};

fn select_ipv4(rows: &[MIB_UNICASTIPADDRESS_ROW], luid: u64) -> Option<Ipv4Addr> {
    rows.iter()
        .filter(|row| !row.SkipAsSource && row.DadState == IpDadStatePreferred)
        .filter_map(|row| unsafe {
            if row.InterfaceLuid.Value != luid || row.Address.si_family != AF_INET {
                return None;
            }
            let ip = Ipv4Addr::from(row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
            (!ip.is_unspecified()).then_some(ip)
        })
        .min_by_key(|ip| ip.is_link_local())
}

#[tauri::command]
pub async fn usg0_ipv4() -> Result<String, &'static str> {
    unsafe {
        let mut luid = Default::default();
        if ConvertInterfaceAliasToLuid(w!("usg0"), &mut luid) != 0 {
            return Err("未找到网络适配器 usg0");
        }
        read_ipv4(luid.Value)
            .map_err(|_| "无法读取 usg0 的 IPv4 地址")?
            .map(|ip| ip.to_string())
            .ok_or("usg0 没有可用的 IPv4 地址")
    }
}

fn read_ipv4(luid: u64) -> Result<Option<Ipv4Addr>, ()> {
    unsafe {
        let mut table = std::ptr::null_mut();
        if GetUnicastIpAddressTable(AF_INET, &mut table) != 0 || table.is_null() {
            return Err(());
        }
        // IP Helper allocates NumEntries contiguous rows after the table header.
        let rows = std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).Table).cast(),
            (*table).NumEntries as usize,
        );
        let address = select_ipv4(rows, luid);
        FreeMibTable(table.cast());
        Ok(address)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_windows_loopback_in_network_byte_order() {
        use windows_sys::Win32::NetworkManagement::IpHelper::{
            ConvertInterfaceIndexToLuid, GetBestInterface,
        };
        unsafe {
            let mut index = 0;
            let mut luid = Default::default();
            let addr = u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets());
            assert_eq!(GetBestInterface(addr, &mut index), 0);
            assert_eq!(ConvertInterfaceIndexToLuid(index, &mut luid), 0);
            assert_eq!(read_ipv4(luid.Value), Ok(Some(Ipv4Addr::LOCALHOST)));
        }
    }

    fn row(luid: u64, ip: [u8; 4]) -> MIB_UNICASTIPADDRESS_ROW {
        let mut row = MIB_UNICASTIPADDRESS_ROW::default();
        row.InterfaceLuid.Value = luid;
        row.DadState = IpDadStatePreferred;
        let mut addr = windows_sys::Win32::Networking::WinSock::SOCKADDR_IN {
            sin_family: AF_INET,
            ..Default::default()
        };
        addr.sin_addr.S_un.S_addr = u32::from_ne_bytes(ip);
        row.Address.Ipv4 = addr;
        row
    }

    #[test]
    fn only_paste_preferred_source_addresses_on_the_selected_adapter() {
        let other = row(1, [192, 0, 2, 1]);
        let mut skipped = row(2, [192, 0, 2, 2]);
        skipped.SkipAsSource = true;
        let mut tentative = row(2, [192, 0, 2, 3]);
        tentative.DadState = windows_sys::Win32::Networking::WinSock::IpDadStateTentative;
        assert_eq!(select_ipv4(&[other, skipped, tentative], 2), None);
        let link = row(2, [169, 254, 1, 2]);
        let primary = row(2, [192, 0, 2, 10]);
        assert_eq!(
            select_ipv4(&[other, link, primary], 2),
            Some(Ipv4Addr::new(192, 0, 2, 10))
        );
    }
}
