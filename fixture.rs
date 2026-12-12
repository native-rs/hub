fn main(){
use std::io::Write;
if std::env::args().nth(1).is_some(){
 native_contracts::runtime::register_self("native.pack").unwrap();
} else {
 let mut f=std::fs::OpenOptions::new().append(true).create(true).open(std::env::var("TEST_LOG").unwrap()).unwrap();
 writeln!(f,"called").unwrap();
}
}