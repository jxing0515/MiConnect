use anyhow::{Context, Result, bail, ensure};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Security::{
    Cryptography::{
        CERT_FIND_SUBJECT_CERT, CERT_INFO, CERT_NAME_SIMPLE_DISPLAY_TYPE,
        CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_BINARY,
        CERT_QUERY_OBJECT_FILE, CMSG_SIGNER_INFO, CMSG_SIGNER_INFO_PARAM, CertCloseStore,
        CertFindCertificateInStore, CertFreeCertificateContext, CertGetNameStringW, CryptMsgClose,
        CryptMsgGetParam, CryptQueryObject, HCERTSTORE, PKCS_7_ASN_ENCODING, X509_ASN_ENCODING,
    },
    WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO, WinVerifyTrust,
    },
};

pub const XIAOMI_PUBLISHER: &str = "北京小米智能科技有限公司";

const WTD_UI_NONE: u32 = 2;
const WTD_REVOKE_NONE: u32 = 0;
const WTD_CHOICE_FILE: u32 = 1;
const WTD_STATEACTION_VERIFY: u32 = 1;
const WTD_STATEACTION_CLOSE: u32 = 2;

fn verify_trust(path: &[u16]) -> Result<()> {
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        hFile: std::ptr::null_mut(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data: WINTRUST_DATA = unsafe { std::mem::zeroed() };
    data.cbStruct = std::mem::size_of::<WINTRUST_DATA>() as u32;
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous.pFile = &mut file as *mut WINTRUST_FILE_INFO;
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let result = unsafe {
        WinVerifyTrust(
            std::ptr::null_mut(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        )
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe {
        WinVerifyTrust(
            std::ptr::null_mut(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
    }
    ensure!(
        result == 0,
        "WinVerifyTrust failed: 0x{:08X}",
        result as u32
    );
    Ok(())
}

fn signer_simple_name(path: &[u16]) -> Result<String> {
    let mut encoding = 0u32;
    let mut content_type = 0u32;
    let mut format_type = 0u32;
    let mut store: HCERTSTORE = std::ptr::null_mut();
    let mut message: *mut std::ffi::c_void = std::ptr::null_mut();
    let ok = unsafe {
        CryptQueryObject(
            CERT_QUERY_OBJECT_FILE,
            path.as_ptr().cast(),
            CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
            CERT_QUERY_FORMAT_FLAG_BINARY,
            0,
            &mut encoding,
            &mut content_type,
            &mut format_type,
            &mut store,
            &mut message,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        bail!(
            "CryptQueryObject failed: {}",
            std::io::Error::last_os_error()
        );
    }
    let result = (|| -> Result<String> {
        let mut needed = 0u32;
        let ok = unsafe {
            CryptMsgGetParam(
                message,
                CMSG_SIGNER_INFO_PARAM,
                0,
                std::ptr::null_mut(),
                &mut needed,
            )
        };
        if ok == 0 || needed == 0 {
            bail!(
                "CryptMsgGetParam signer size failed: {}",
                std::io::Error::last_os_error()
            );
        }
        let words = (needed as usize + 7) / 8;
        let mut buffer = vec![0u64; words];
        let mut capacity = (buffer.len() * 8) as u32;
        let ok = unsafe {
            CryptMsgGetParam(
                message,
                CMSG_SIGNER_INFO_PARAM,
                0,
                buffer.as_mut_ptr().cast(),
                &mut capacity,
            )
        };
        if ok == 0 {
            bail!(
                "CryptMsgGetParam signer failed: {}",
                std::io::Error::last_os_error()
            );
        }
        let signer = unsafe { &*(buffer.as_ptr() as *const CMSG_SIGNER_INFO) };
        let mut cert_info: CERT_INFO = unsafe { std::mem::zeroed() };
        cert_info.Issuer = signer.Issuer;
        cert_info.SerialNumber = signer.SerialNumber;
        let certificate = unsafe {
            CertFindCertificateInStore(
                store,
                X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
                0,
                CERT_FIND_SUBJECT_CERT,
                (&raw const cert_info).cast(),
                std::ptr::null(),
            )
        };
        if certificate.is_null() {
            bail!("Signer certificate not found");
        }
        let length = unsafe {
            CertGetNameStringW(
                certificate,
                CERT_NAME_SIMPLE_DISPLAY_TYPE,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        let name = if length > 1 {
            let mut name = vec![0u16; length as usize];
            let written = unsafe {
                CertGetNameStringW(
                    certificate,
                    CERT_NAME_SIMPLE_DISPLAY_TYPE,
                    0,
                    std::ptr::null_mut(),
                    name.as_mut_ptr(),
                    length,
                )
            };
            if written == 0 {
                String::new()
            } else {
                let end = name[..written as usize]
                    .iter()
                    .position(|&value| value == 0)
                    .unwrap_or(written as usize);
                String::from_utf16_lossy(&name[..end])
            }
        } else {
            String::new()
        };
        unsafe { CertFreeCertificateContext(certificate) };
        Ok(name)
    })();
    if !message.is_null() {
        unsafe { CryptMsgClose(message) };
    }
    if !store.is_null() {
        unsafe { CertCloseStore(store, 0) };
    }
    result
}

pub fn verify_signed(path: &Path, publisher: &str) -> Result<()> {
    ensure!(path.is_file(), "缺少签名文件: {}", path.display());
    let path = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<u16>>();
    verify_trust(&path).with_context(|| format!("签名校验失败: {}", path_display(&path)))?;
    let signer = signer_simple_name(&path).context("无法读取签名发布者")?;
    ensure!(
        signer == publisher,
        "发布者不匹配: {signer} (expected {publisher})"
    );
    Ok(())
}

fn path_display(path: &[u16]) -> String {
    let end = path
        .iter()
        .position(|&value| value == 0)
        .unwrap_or(path.len());
    String::from_utf16_lossy(&path[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_rejected_before_native_checks() {
        let missing = std::env::temp_dir().join(format!(
            "xiaomi-connect-signature-missing-{}.exe",
            std::process::id()
        ));
        let error = verify_signed(&missing, XIAOMI_PUBLISHER).unwrap_err();
        assert!(error.to_string().contains("缺少签名文件"));
        assert!(!XIAOMI_PUBLISHER.is_empty());
    }
}
