use crate::pipe::model_store::ModelSpec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeuralModel {
    MiGan,
    Lama,
}

const MIGAN_SPEC: ModelSpec = ModelSpec {
    file_name: "migan-512-generator.onnx",
    url: "https://huggingface.co/FreeHugsForRobots/ps-inpaint-migan/resolve/main/migan-512-generator.onnx",
    sha256: "40b78086443a1104b6aa47b19f91fd8679857ae1583e3730d72d6298f1a232f6",
    size_bytes: 28_098_112,
};

const LAMA_SPEC: ModelSpec = ModelSpec {
    file_name: "lama-manga.onnx",
    url: "https://huggingface.co/mayocream/lama-manga-onnx/resolve/main/lama-manga.onnx",
    sha256: "4512adab295ee5a5e02ccd1bdf8d45dccbac88309d9cff1532ffd5de876f02a4",
    size_bytes: 207_482_644,
};

impl NeuralModel {
    pub fn spec(self) -> &'static ModelSpec {
        match self {
            Self::MiGan => &MIGAN_SPEC,
            Self::Lama => &LAMA_SPEC,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::MiGan => "mi-gan",
            Self::Lama => "lama",
        }
    }
}
