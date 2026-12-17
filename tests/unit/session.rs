use super::*;

#[test]
fn keeps_cookies_the_store_updates() {
    let mut jar = Jar::default();
    jar.store(&[
        ".BRBAUTH=a; Path=/".into(),
        "region=lv".into(),
        "junk".into(),
    ]);
    jar.store(&[".BRBAUTH=b; HttpOnly".into(), "region=; Max-Age=0".into()]);
    assert_eq!(jar.header(), ".BRBAUTH=b");
}
