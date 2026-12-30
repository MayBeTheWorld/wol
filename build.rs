fn main() {
  // Frontend assets are embedded into the release binary by rust-embed.
  println!("cargo:rerun-if-changed=www");
}
