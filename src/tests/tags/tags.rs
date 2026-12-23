use contracts::{
    FaceObservation, FavoriteFolder, PhotoAnalysis, PhotoAnalysisStore, PhotoClassification,
    TagStore,
};
use tags::SqliteTags;

fn folder(
    id: &str,
    parent: Option<&str>,
    name: &str,
    path: Option<&str>,
    sort: i32,
) -> FavoriteFolder {
    FavoriteFolder {
        id: id.to_owned(),
        parent_id: parent.map(str::to_owned),
        name: name.to_owned(),
        path: path.map(str::to_owned),
        sort,
    }
}

#[test]
fn tags_create_list_assign_and_delete() {
    let store = SqliteTags::open_in_memory().unwrap();
    let work = store.create_tag("工作", Some("#f00".into())).unwrap();
    let _life = store.create_tag("生活", None).unwrap();
    assert!(store.create_tag("工作", None).is_err());
    assert!(store.create_tag("   ", None).is_err());

    let names: Vec<_> = store
        .list_tags()
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, vec!["工作", "生活"]);

    store
        .set_tags("/tmp/a.txt", std::slice::from_ref(&work.id))
        .unwrap();
    store
        .set_tags("/tmp/b.txt", std::slice::from_ref(&work.id))
        .unwrap();
    assert_eq!(store.tags_for("/tmp/a.txt").unwrap(), vec![work.clone()]);
    assert_eq!(
        store.paths_for_tag(&work.id).unwrap(),
        vec!["/tmp/a.txt", "/tmp/b.txt"]
    );

    // 重新设置会整体替换。
    store.set_tags("/tmp/a.txt", &[]).unwrap();
    assert!(store.tags_for("/tmp/a.txt").unwrap().is_empty());
    assert!(store.set_tags("/tmp/c.txt", &["tag-999".into()]).is_err());

    store.delete_tag(&work.id).unwrap();
    assert!(store.tags_for("/tmp/b.txt").unwrap().is_empty());
    assert!(store.delete_tag(&work.id).is_err());
}

#[test]
fn usage_order_puts_frequent_first_then_recent() {
    let store = SqliteTags::open_in_memory().unwrap();
    let frequent = store.create_tag("常用", None).unwrap();
    let older = store.create_tag("较早", None).unwrap();
    let recent = store.create_tag("最近", None).unwrap();

    // 常用标签挂到两个文件上，使用次数最多。
    store
        .set_tags("/tmp/1", std::slice::from_ref(&frequent.id))
        .unwrap();
    store
        .set_tags("/tmp/2", std::slice::from_ref(&frequent.id))
        .unwrap();
    // 重复给同一个文件设置同一标签，不重复计次。
    store
        .set_tags("/tmp/1", std::slice::from_ref(&frequent.id))
        .unwrap();
    store
        .set_tags("/tmp/3", std::slice::from_ref(&older.id))
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    store
        .set_tags("/tmp/4", std::slice::from_ref(&recent.id))
        .unwrap();

    let names: Vec<_> = store
        .list_tags_by_usage()
        .unwrap()
        .into_iter()
        .map(|tag| tag.name)
        .collect();
    assert_eq!(names, vec!["常用", "最近", "较早"]);
}

#[test]
fn ratings_round_trip_and_clear() {
    let store = SqliteTags::open_in_memory().unwrap();
    assert_eq!(store.rating_for("/tmp/a").unwrap(), 0);
    store.set_rating("/tmp/a", 4).unwrap();
    assert_eq!(store.rating_for("/tmp/a").unwrap(), 4);
    store.set_rating("/tmp/a", 0).unwrap();
    assert_eq!(store.rating_for("/tmp/a").unwrap(), 0);
    assert!(store.set_rating("/tmp/a", 6).is_err());
}

#[test]
fn nested_folders_reject_cycles_and_delete_subtree() {
    let store = SqliteTags::open_in_memory().unwrap();
    store
        .save_folder(folder("root", None, "根", None, 0))
        .unwrap();
    store
        .save_folder(folder("child", Some("root"), "子", Some("/Users"), 1))
        .unwrap();
    store
        .save_folder(folder("grand", Some("child"), "孙", None, 2))
        .unwrap();
    assert_eq!(store.list_folders().unwrap().len(), 3);

    // 环：把 root 挂到 grand 下面。
    let cycle = store.save_folder(folder("root", Some("grand"), "根", None, 0));
    assert!(cycle.is_err());
    // 父节点不存在。
    assert!(store
        .save_folder(folder("x", Some("missing"), "x", None, 0))
        .is_err());
    // 自己是自己的父节点。
    assert!(store
        .save_folder(folder("self", Some("self"), "self", None, 0))
        .is_err());

    store.delete_folder("root").unwrap();
    assert!(store.list_folders().unwrap().is_empty());
    assert!(store.delete_folder("root").is_err());
}

fn sample_analysis(path: &str) -> PhotoAnalysis {
    PhotoAnalysis {
        path: path.to_owned(),
        classifications: vec![PhotoClassification {
            identifier: "animal_cat".into(),
            display_name: "猫".into(),
            tag_type: "animal".into(),
            confidence: 0.9,
        }],
        tags: vec!["猫".into(), "室内".into()],
        ocr_text: Some("生日快乐".into()),
        faces: vec![FaceObservation {
            x: 0.1,
            y: 0.2,
            width: 0.3,
            height: 0.4,
            feature_print: Some("AAAA".into()),
        }],
    }
}

#[test]
fn photo_analysis_round_trips_and_persists_to_file() {
    let dir = std::env::temp_dir().join(format!(
        "tags-analysis-{}.db",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let analysis = sample_analysis("/tmp/cat.png");
    {
        let store = SqliteTags::open(&dir).unwrap();
        assert_eq!(store.analysis_for("/tmp/cat.png").unwrap(), None);
        store.save_analysis(&analysis).unwrap();
        assert_eq!(
            store.analysis_for("/tmp/cat.png").unwrap(),
            Some(analysis.clone())
        );
    }
    let store = SqliteTags::open(&dir).unwrap();
    assert_eq!(store.analysis_for("/tmp/cat.png").unwrap(), Some(analysis));
    store.delete_analysis("/tmp/cat.png").unwrap();
    assert_eq!(store.analysis_for("/tmp/cat.png").unwrap(), None);
    drop(store);
    std::fs::remove_file(&dir).ok();
}

#[test]
fn photo_analysis_follows_transfer_and_delete_path() {
    let store = SqliteTags::open_in_memory().unwrap();
    let analysis = sample_analysis("/tmp/a.png");
    store.save_analysis(&analysis).unwrap();

    store
        .transfer_path("/tmp/a.png", "/tmp/b.png", false)
        .unwrap();
    assert_eq!(store.analysis_for("/tmp/a.png").unwrap(), None);
    assert_eq!(
        store.analysis_for("/tmp/b.png").unwrap(),
        Some(sample_analysis("/tmp/b.png"))
    );

    store.delete_path("/tmp/b.png").unwrap();
    assert_eq!(store.analysis_for("/tmp/b.png").unwrap(), None);
}

#[test]
fn photo_analysis_stats_and_failure_tracking() {
    let store = SqliteTags::open_in_memory().unwrap();
    let analysis = sample_analysis("/tmp/cat.png");
    store
        .save_analysis_with_source(&analysis, 1234, 5678)
        .unwrap();
    assert_eq!(
        store.analysis_source("/tmp/cat.png").unwrap(),
        Some((1234, 5678))
    );
    store
        .record_failure("/tmp/dog.png", "vision failed")
        .unwrap();
    let stats = store.stats().unwrap();
    assert_eq!(stats.analyzed_count, 1);
    assert_eq!(stats.tagged_count, 1);
    assert_eq!(stats.ocr_count, 1);
    assert_eq!(stats.face_count, 1);
    assert_eq!(stats.failed_count, 1);
    assert!(stats.last_analyzed_at_ms.is_some());

    // 重新分析成功后清除失败记录。
    store
        .save_analysis_with_source(&analysis, 1234, 5678)
        .unwrap();
    let stats = store.stats().unwrap();
    assert_eq!(stats.analyzed_count, 1);
    assert_eq!(stats.failed_count, 1);
    store
        .record_failure("/tmp/cat.png", "retry failed")
        .unwrap();
    store
        .save_analysis_with_source(&analysis, 4321, 9999)
        .unwrap();
    assert_eq!(
        store.analysis_source("/tmp/cat.png").unwrap(),
        Some((4321, 9999))
    );
    assert_eq!(store.stats().unwrap().failed_count, 1);
    store.delete_analysis("/tmp/cat.png").unwrap();
    assert_eq!(store.stats().unwrap().failed_count, 1);
    store.delete_analysis("/tmp/dog.png").unwrap();
    let stats = store.stats().unwrap();
    assert_eq!(stats.analyzed_count, 0);
    assert_eq!(stats.failed_count, 0);
}
