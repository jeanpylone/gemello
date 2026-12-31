use super::http::{Base, date, decode, encode};
use super::*;

fn config(kind: Kind, address: &str) -> Config {
    Config {
        kind,
        name: String::new(),
        address: address.into(),
        user: String::new(),
        password: String::new(),
        region: String::new(),
        certificate: None,
    }
}

#[test]
fn addresses() {
    let sftp = |a: &str| sftp::Address::parse(&config(Kind::Sftp, a)).map(|a| a.to_string());
    for (a, b) in [
        ("nas.local/photos/", "sftp://nas.local/photos"),
        ("sftp://me@nas:2222/a b", "sftp://me@nas:2222/a b"),
        ("me@[::1]:22", "sftp://me@[::1]:22"),
        ("nas/", "sftp://nas/"),
        ("nas", "sftp://nas"),
    ] {
        assert_eq!(sftp(a).unwrap(), b);
    }
    // Nothing that `ssh` would take for an option or a command.
    for a in [
        "-oProxyCommand=x/a",
        "me:pw@nas",
        "a b/c",
        "",
        "nas:x/",
        "-x@nas/",
        "$(id)",
    ] {
        assert!(sftp(a).is_err(), "{a}");
    }
    let b = Base::parse("cloud.example/remote.php/dav/été 1/").unwrap();
    assert_eq!(
        b.url(&b.path),
        "https://cloud.example/remote.php/dav/%C3%A9t%C3%A9%201"
    );
    assert!(Base::parse("https://me:pw@cloud.example/").is_err());
    assert!(Base::parse("ftp://cloud.example/").is_err());
}

#[test]
fn encodings_and_dates() {
    assert_eq!(encode("a+é/b".as_bytes(), b"/"), "a%2B%C3%A9/b");
    assert_eq!(decode(b"a%2B%C3%A9%2"), "a+é%2".as_bytes());
    let ns = 1_000_000_000;
    assert_eq!(date("Sun, 06 Nov 1994 08:49:37 GMT"), 784_111_777 * ns);
    assert_eq!(date("2009-10-12T17:50:30.000Z"), 1_255_369_830 * ns);
    assert_eq!(date("2024-02-29T00:00:00Z"), 1_709_164_800 * ns);
    assert_eq!(date("yesterday"), 0);
}

/// The examples of the Amazon S3 documentation.
#[test]
fn s3_signatures() {
    let s = s3::Sign {
        host: "examplebucket.s3.amazonaws.com",
        region: "us-east-1",
        now: "20130524T000000Z",
        user: "AKIAIOSFODNN7EXAMPLE",
        secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
    };
    assert_eq!(
        s.header("/test.txt", "", Some("bytes=0-9")),
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
         SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
         Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
    );
    let list = s.header("/", "max-keys=2&prefix=J", None);
    let signature = "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7";
    assert!(list.ends_with(signature), "{list}");
}

#[test]
fn listings() {
    let t = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:x='a>b'><!-- <d:response> -->
 <d:response><d:href>/dav/me/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
 <d:response><d:href>http://h/dav/me/L%27%C3%A9t%C3%A9/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype><d:getlastmodified>Sun, 06 Nov 1994 08:49:37 GMT</d:getlastmodified></d:prop></d:propstat></d:response>
 <d:response><d:href>/dav/me/a&amp;b.txt</d:href><d:propstat><d:prop><d:resourcetype/><d:getcontentlength>42</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
</d:multistatus>"#;
    let i = webdav::items(t);
    assert_eq!(i.len(), 2);
    assert_eq!(
        (i[0].name.as_slice(), i[0].kind),
        ("L'été".as_bytes(), EntryKind::Dir)
    );
    assert_eq!((i[1].name.as_slice(), i[1].size), (&b"a&b.txt"[..], 42));

    let t = "<ListBucketResult><IsTruncated>true</IsTruncated><Contents><Key>a+b/c%2Bd</Key>\
             <LastModified>2009-10-12T17:50:30.000Z</LastModified><Size>7</Size><Owner><ID>1</ID></Owner></Contents>\
             <NextContinuationToken>x/=</NextContinuationToken></ListBucketResult>";
    let (o, next) = s3::objects(t);
    assert_eq!((o[0].key.as_slice(), o[0].size), (&b"a b/c+d"[..], 7));
    assert!(o[0].mtime > 0);
    assert_eq!(next.as_deref(), Some("x/="));
}

/// The examples of RFC 2617 and RFC 7616.
#[test]
fn digest_answers() {
    use super::login::Challenge;
    let old = "Basic realm=\"x\", Digest realm=\"testrealm@host.com\", qop=\"auth,auth-int\", \
               nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\"";
    let a = Challenge::parse(old).unwrap().answer(
        ("Mufasa", "Circle Of Life"),
        ("GET", "/dir/index.html"),
        1,
        "0a4f113b",
    );
    assert!(
        a.contains("response=\"6629fae49393a05397450978507c4ef1\""),
        "{a}"
    );
    assert!(a.contains("nc=00000001") && a.contains("opaque=\"5ccc"));
    let new = "Digest realm=\"http-auth@example.org\", qop=\"auth, auth-int\", algorithm=SHA-256, \
               nonce=\"7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v\", opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\"";
    let a = Challenge::parse(new).unwrap().answer(
        ("Mufasa", "Circle of Life"),
        ("GET", "/dir/index.html"),
        1,
        "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ",
    );
    let response = "753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1";
    assert!(a.contains(response), "{a}");
    for no in [
        "Basic realm=\"digest\"",
        "Digest realm=\"x\"",
        "Digest realm=\"x\", nonce=\"y\", algorithm=SHA-512-256",
        "Digest realm=\"x\", nonce=\"y\", qop=\"auth-int\"",
        "",
    ] {
        assert!(Challenge::parse(no).is_none(), "{no}");
    }
}

#[test]
fn sums_told_by_s3() {
    let sum = |tag: &str| {
        let t = format!(
            "<ListBucketResult><Contents><Key>a</Key><ETag>{tag}</ETag></Contents></ListBucketResult>"
        );
        s3::objects(&t).0[0].md5
    };
    let m = sum("&quot;900150983cd24fb0d6963f7d28e17f72&quot;").unwrap();
    assert_eq!(m[..2], [0x90, 0x01]);
    // In parts, or not a sum.
    assert_eq!(sum("\"900150983cd24fb0d6963f7d28e17f72-3\""), None);
    assert_eq!(sum(""), None);
}
