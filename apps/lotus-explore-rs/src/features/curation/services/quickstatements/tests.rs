// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `quickstatements`, in their own file.

use super::*;

#[test]
fn falls_back_to_home_for_empty_commands() {
    assert_eq!(build_qs_link("   \n  "), QS_HOME);
}

#[test]
fn prefills_the_production_tool_through_the_fragment() {
    let url = build_qs_link("CREATE\nLAST|Len|\"A\"\n");
    assert_eq!(
        url,
        "https://quickstatements.toolforge.org/#/v1=CREATE%7C%7CLAST%7CLen%7C%22A%22"
    );
    assert!(!url.contains("qs-dev"), "never the development instance");
}

#[test]
fn blank_lines_do_not_become_empty_commands() {
    assert_eq!(
        build_qs_link("CREATE\n\n\nLAST|Len|\"A\""),
        build_qs_link("CREATE\nLAST|Len|\"A\"")
    );
}
