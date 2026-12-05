//! Links the C++ standard library on Android. `oxijolt-sys` names it on
//! Linux and Apple platforms but not on Android, where an app that uses
//! physics would otherwise fail to load (`__cxa_pure_virtual` missing). The
//! NDK's linker finds its static libc++ in the sysroot.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-link-lib=c++_static");
        println!("cargo:rustc-link-lib=c++abi");
    }
}
