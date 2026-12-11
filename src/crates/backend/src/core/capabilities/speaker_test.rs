//! Plays a sound to check the speaker volume.

super::action_capability!(
    SpeakerTestCapability for SpeakerTest via "SpeakerTestCapabilityRouter",
    { "play_test_sound" => play_test_sound }
);
