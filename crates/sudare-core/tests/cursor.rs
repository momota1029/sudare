use proptest::prelude::*;
use sudare_core::{
    Affinity::{After, Before},
    EditError, Selection, Side, Snapshot, SourceEdit, SourcePoint, SourceRange, TextProjection,
};

#[test]
fn navigation_and_projection_use_extended_graphemes() {
    let text = "x e\u{301}🇯🇵\r\n👩‍🔬字";
    let projection = TextProjection::new(text, SourceRange::new(2, text.len())).unwrap();
    let graphemes = ["e\u{301}", "🇯🇵", "\r\n", "👩‍🔬", "字"];
    let mut from = SourcePoint::new(2, After);
    for grapheme in graphemes {
        let next = from.next_grapheme(text).unwrap();
        assert_eq!(&text[from.byte..next.byte], grapheme);
        assert_eq!(
            next.previous_grapheme(text),
            Ok(SourcePoint::new(from.byte, After))
        );
        from = next;
    }
    assert_eq!(from.byte, text.len());
    for (affinity, byte) in [(Before, 2), (After, 5)] {
        assert_eq!(
            projection.to_source(SourcePoint::new(1, affinity)),
            Ok(SourcePoint::new(byte, affinity))
        );
        assert_eq!(
            projection.to_display(SourcePoint::new(3, affinity)),
            Ok(SourcePoint::new(byte - 2, affinity))
        );
    }
    assert_eq!(
        projection.to_source(SourcePoint::new(2, After)),
        Err(EditError::InvalidCharBoundary)
    );
}

#[test]
fn headings_and_math_map_to_original_bytes() {
    let source = r"猫\subsection*[short]{題名} \(\frac{a}{b}\)";
    let snapshot = Snapshot::parse(source.into());
    let heading = &snapshot.nodes()[1];
    let title = heading.heading_title().unwrap();
    assert_eq!(title.slice(source), Some("題名"));
    let title_projection = TextProjection::new(source, title).unwrap();
    assert_eq!(
        title_projection
            .to_source(SourcePoint::new("題".len(), After))
            .unwrap()
            .byte,
        title.start + "題".len()
    );

    let math = snapshot.nodes().last().unwrap().math_spans().unwrap();
    assert_eq!(math.whole.slice(source), Some(r"\(\frac{a}{b}\)"));
    assert_eq!(math.body.slice(source), Some(r"\frac{a}{b}"));
    assert_eq!(
        math.inside(Side::Start),
        SourcePoint::new(math.whole.start + 2, After)
    );
    assert_eq!(
        math.inside(Side::End),
        SourcePoint::new(math.whole.end - 2, Before)
    );
    let backwards = Selection {
        anchor: math.outside(Side::End),
        head: math.outside(Side::Start),
    };
    assert_eq!(backwards.range(), math.whole);
    assert_eq!(backwards.range().slice(source), math.whole.slice(source));
}

#[test]
fn edit_mapping_keeps_affinity_and_moves_the_suffix() {
    let source = "日本🦊語";
    let insert = SourceEdit {
        range: SourceRange::new(3, 3),
        replacement: "🙂".into(),
    };
    assert_eq!(
        SourcePoint::new(3, Before).map_edit(source, &insert),
        Ok(SourcePoint::new(3, Before))
    );
    assert_eq!(
        SourcePoint::new(3, After).map_edit(source, &insert),
        Ok(SourcePoint::new(7, After))
    );
    let replace = SourceEdit {
        range: SourceRange::new(3, 10),
        replacement: "い".into(),
    };
    assert_eq!(
        SourcePoint::new(6, Before).map_edit(source, &replace),
        Ok(SourcePoint::new(3, Before))
    );
    assert_eq!(
        SourcePoint::new(6, After).map_edit(source, &replace),
        Ok(SourcePoint::new(6, After))
    );
    assert_eq!(
        SourcePoint::new(10, Before).map_edit(source, &replace),
        Ok(SourcePoint::new(6, Before))
    );
    let selection = Selection {
        anchor: SourcePoint::new(13, Before),
        head: SourcePoint::new(3, Before),
    };
    let shifted = selection.map_edit(source, &replace).unwrap();
    assert_eq!(shifted.anchor.byte, 9);
    assert_eq!(shifted.head.byte, 3);
}

proptest! {
    #[test]
    fn remapped_points_are_valid_utf8_boundaries(
        source in any::<String>(),
        replacement in any::<String>(),
        a in any::<usize>(),
        b in any::<usize>(),
    ) {
        let boundaries: Vec<_> = source.char_indices().map(|(offset, _)| offset)
            .chain([source.len()]).collect();
        let a = boundaries[a % boundaries.len()];
        let b = boundaries[b % boundaries.len()];
        let edit = SourceEdit { range: SourceRange::new(a.min(b), a.max(b)), replacement };
        let mut updated = source.clone();
        edit.apply_to(&mut updated).unwrap();
        for byte in boundaries {
            for affinity in [Before, After] {
                let mapped = SourcePoint::new(byte, affinity).map_edit(&source, &edit).unwrap();
                prop_assert!(updated.is_char_boundary(mapped.byte));
                prop_assert_eq!(mapped.affinity, affinity);
            }
        }
    }
}
