use hvk_tool::compiler::lexer::{Kind, Lexer};

#[test]
fn t6_strings_and_long_comments() {
    let mut lexer = Lexer::new(
        b"--[=[ignored\r\n]=]\r\nlocal x = 'a\\000\\255\\q' .. [==[\r\nhello\rworld]==]",
    );
    let local = lexer.next_token().unwrap();
    assert_eq!(local.kind, Kind::Keyword("local".into()));
    assert_eq!(local.line, 3);
    lexer.next_token().unwrap();
    lexer.next_token().unwrap();
    assert_eq!(
        lexer.next_token().unwrap().kind,
        Kind::String(vec![b'a', 0, 255, b'q'])
    );
    assert_eq!(
        lexer.next_token().unwrap().kind,
        Kind::Symbol(b"..".to_vec())
    );
    assert_eq!(
        lexer.next_token().unwrap().kind,
        Kind::String(b"hello\nworld".to_vec())
    );
    assert_eq!(lexer.next_token().unwrap().kind, Kind::Eof);
}

#[test]
fn numeral_spelling_and_errors() {
    let mut lexer = Lexer::new(b".5 1e-2 0x123hl ... <<");
    for expected in [b".5".as_slice(), b"1e-2", b"0x123hl"] {
        assert_eq!(
            lexer.next_token().unwrap().kind,
            Kind::Numeral(expected.to_vec())
        );
    }
    assert_eq!(
        lexer.next_token().unwrap().kind,
        Kind::Symbol(b"...".to_vec())
    );
    assert_eq!(
        lexer.next_token().unwrap().kind,
        Kind::Symbol(b"<".to_vec())
    );
    for bad in [b"'\\256'".as_slice(), b"'unterminated", b"[[unterminated"] {
        assert!(Lexer::new(bad).next_token().is_err());
    }
}
