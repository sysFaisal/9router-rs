//! Port dari 9router `src/app/api/media-providers/index.js` (1:1).


//! Tree root `/media-providers` (pola v1/models).
#[path = "tts"]
pub mod tts {
    #[path = "voices"]
    pub mod voices {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "elevenlabs"]
    pub mod elevenlabs {
        #[path = "voices"]
        pub mod voices {
            #[path = "route.rs"]
            pub mod route;
        }
        #[path = "models"]
        pub mod models {
            #[path = "route.rs"]
            pub mod route;
        }
    }
    #[path = "deepgram"]
    pub mod deepgram {
        #[path = "voices"]
        pub mod voices {
            #[path = "route.rs"]
            pub mod route;
        }
    }
    #[path = "inworld"]
    pub mod inworld {
        #[path = "voices"]
        pub mod voices {
            #[path = "route.rs"]
            pub mod route;
        }
    }
    #[path = "minimax"]
    pub mod minimax {
        #[path = "voices"]
        pub mod voices {
            #[path = "route.rs"]
            pub mod route;
        }
    }
}
