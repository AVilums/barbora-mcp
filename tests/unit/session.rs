use super::*;

#[test]
fn keeps_cookies_the_store_updates() {
    let mut jar = Jar::default();
    jar.store(
        "/",
        &[
            ".BRBAUTH=a; Path=/".into(),
            "region=lv".into(),
            "junk".into(),
        ],
    );
    jar.store(
        "/",
        &[".BRBAUTH=b; HttpOnly".into(), "region=; Max-Age=0".into()],
    );
    assert_eq!(jar.header("/").unwrap(), ".BRBAUTH=b");
}

#[test]
fn respects_cookie_path_expiry_and_max_age_precedence() {
    let mut jar = Jar::default();
    jar.store(
        "/cart/item",
        &[
            ".BRBAUTH=a; Path=/".into(),
            "region=lv".into(),
            "old=a; Expires=Wed, 21 Oct 2015 07:28:00 GMT".into(),
            "live=b; Max-Age=300; Expires=Wed, 21 Oct 2015 07:28:00 GMT".into(),
        ],
    );
    assert_eq!(
        jar.header("/cart").unwrap(),
        "region=lv; live=b; .BRBAUTH=a"
    );
    assert_eq!(jar.header("/carts").unwrap(), ".BRBAUTH=a");
    jar.store("/", &[".BRBAUTH=a; Max-Age=-1".into()]);
    assert!(jar.header("/cart").is_none());
}
