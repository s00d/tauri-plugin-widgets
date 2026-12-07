//! The plugin's only Rust test binary (`cargo test --test it`). Modules by kind:
//! `model_*` (state machine vs a reference model), `story_*` (Given / When / Then chains),
//! `corpus_*` (shared fixtures and snapshots). Platform / feature gates live in each module
//! (`#![cfg(...)]`); IPC modules are desktop only, as is `common`.

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod common;

mod model_activity;
mod model_apply;
mod model_codec;
mod model_ids;
mod model_images;
mod model_ipc;
mod model_lifecycle;
mod model_receipt;
mod model_resolve;
mod model_state;
mod model_store;
mod model_trace;

mod story_acl;
mod story_activity_small;
mod story_activity_template_env;
mod story_board;
mod story_config_file;
mod story_config_pipeline;
mod story_env_render;
mod story_image_prefetch;
mod story_images;
mod story_island;
mod story_island_lifecycle;
mod story_macos_store;
mod story_page_reload;
mod story_plugin_config;
mod story_quick_actions;
mod story_render_safety;
mod story_render_size;
mod story_resolve_chains;
mod story_scheduler;
mod story_source_fetch;
mod story_store_bom;
mod story_store_unreadable;
mod story_stored_values;
mod story_taps;
mod story_transports;
mod story_widget_lifecycle;
mod story_window_lifecycle;

mod corpus_activity_push;
mod corpus_adaptive_card;
mod corpus_capabilities;
mod corpus_codec;
mod corpus_codegen;
mod corpus_commands;
mod corpus_complication;
mod corpus_controls;
mod corpus_images;
mod corpus_limits;
mod corpus_normalize;
mod corpus_pending;
mod corpus_rasterize;
mod corpus_resolve;
mod corpus_snapshot;
mod corpus_wire;
