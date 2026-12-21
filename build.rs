fn main() {
    println!("cargo:rerun-if-changed=migrations/orders");
}
