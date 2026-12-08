//! The push sender against an in-process fake APNs / FCM / OAuth server: a model test,
//! user-journey stories and the shared fixture corpus. No real network, no sleeps: token
//! lifetimes run on a hand-moved clock.

mod common;

mod model_sender;

mod corpus_fixtures;
mod story_apns;
mod story_fcm;
