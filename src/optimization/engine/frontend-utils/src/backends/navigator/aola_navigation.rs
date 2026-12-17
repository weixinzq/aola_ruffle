//! Observe only the two public game catalogues and leave the response intact.
use super::{NavigationMethod, Request, SuccessResponse, Url, fetch};
use std::sync::OnceLock;

static OBSERVER: OnceLock<fn(bool, &[u8])> = OnceLock::new();

pub fn install_navigation(observer: fn(bool, &[u8])) {
    let _ = OBSERVER.set(observer);
}

pub(super) struct Capture {
    activity: bool,
    url: String,
}

impl Capture {
    pub(super) fn requested(request: &Request, url: &Url) -> Option<Self> {
        if request.method() != NavigationMethod::Get
            || request.body().is_some()
            || url.host_str() != Some("aola.100bt.com")
            || !matches!(url.scheme(), "https" | "http")
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        let path = url.path().strip_prefix("/play/")?.strip_suffix(".xml")?;
        let name = match path.split_once('~') {
            Some((name, version))
                if !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()) =>
            {
                name
            }
            _ => path,
        };
        let activity = match name {
            "config" => false,
            "sceneitem" => true,
            _ => return None,
        };
        Some(Self {
            activity,
            url: url.to_string(),
        })
    }

    pub(super) fn wrap(self, response: Box<dyn SuccessResponse>) -> Box<dyn SuccessResponse> {
        if response.status() == 200 && !response.redirected() && response.url() == self.url {
            fetch::filter_movie(response, self)
        } else {
            response
        }
    }
}

impl fetch::MovieBodyFilter for Capture {
    async fn complete(self, bytes: Vec<u8>) -> Vec<u8> {
        if let Some(observer) = OBSERVER.get()
            && bytes.len() <= 32 * 1024 * 1024
        {
            let copy = bytes.clone();
            tokio::task::spawn_blocking(move || observer(self.activity, &copy));
        }
        bytes
    }
    fn fallback(&self, _reason: &'static str) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn aola_navigation_limits_urls_and_preserves_bytes() {
        for (url, expected) in [
            (
                "https://aola.100bt.com/play/sceneitem~20261212.xml",
                Some(true),
            ),
            ("https://aola.100bt.com/play/config.xml?v=1", Some(false)),
            ("https://aola.100bt.com/play/config2.xml", None),
            ("https://other.test/play/config.xml", None),
        ] {
            let capture = Capture::requested(&Request::get(url.into()), &Url::parse(url).unwrap());
            assert_eq!(capture.as_ref().map(|v| v.activity), expected);
            if let Some(v) = capture {
                let response = v.wrap(Box::new(fetch::Response {
                    url: url.into(),
                    response_body: fetch::ResponseBody::File(Ok(b"<config/>".to_vec())),
                    text_encoding: None,
                    status: 200,
                    redirected: false,
                }));
                assert_eq!(response.body().await.unwrap(), b"<config/>");
            }
        }
    }
}
