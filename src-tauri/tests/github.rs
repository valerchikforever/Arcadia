#[path="../src/updates.rs"]
mod updates;
#[tokio::test]
#[ignore = "Requires access to GitHub"]
async fn github_live() {
    let info=updates::check().await.unwrap();
    println!("{info}");
    assert_eq!(info["ok"], true);
}
