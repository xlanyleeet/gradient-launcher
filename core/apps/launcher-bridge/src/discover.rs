use serde::Deserialize;
use serde_json::{Value, json};
use theseus::{
    cache, data, install, instance, pack::install_from::CreatePackLocation,
};

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Mod,
    Modpack,
    #[serde(rename = "resourcepack")]
    ResourcePack,
    #[serde(rename = "datapack")]
    DataPack,
    Shader,
    Server,
}

impl Kind {
    const DOWNLOADABLE: [Self; 5] = [
        Self::Modpack,
        Self::Mod,
        Self::ResourcePack,
        Self::DataPack,
        Self::Shader,
    ];

    fn key(&self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::Modpack => "modpack",
            Self::ResourcePack => "resourcepack",
            Self::DataPack => "datapack",
            Self::Shader => "shader",
            Self::Server => "server",
        }
    }

    fn matches_project(self, project_type: &str, loaders: &[String]) -> bool {
        self.key() == project_type
            || (self == Self::DataPack
                && loaders.iter().any(|loader| loader == "datapack"))
    }

    fn content_type(self) -> Option<data::ContentType> {
        match self {
            Self::Mod => Some(data::ContentType::Mod),
            Self::ResourcePack => Some(data::ContentType::ResourcePack),
            Self::DataPack => Some(data::ContentType::DataPack),
            Self::Shader => Some(data::ContentType::Shader),
            Self::Modpack | Self::Server => None,
        }
    }

    fn loader(self, profile: &data::InstanceMetadata) -> Option<&str> {
        match self {
            Self::Mod => Some(profile.applied_content_set.loader.as_str()),
            Self::Shader => Some("iris"),
            Self::ResourcePack => Some("minecraft"),
            Self::DataPack => Some("datapack"),
            Self::Modpack | Self::Server => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(super) enum Request {
    Search {
        source: Option<String>,
        query: String,
        kind: Kind,
        profile: Option<String>,
        offset: Option<String>,
        sort: Option<Sort>,
        game_version: Option<String>,
        loader: Option<data::ModLoader>,
    },
    Versions {
        project: String,
        kind: Kind,
        profile: Option<String>,
    },
    Project {
        project: String,
        kind: Kind,
    },
    ResolveLink {
        url: String,
    },
    Install {
        project: String,
        version: String,
        kind: Kind,
        profile: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Sort {
    Relevance,
    Downloads,
    Newest,
    Updated,
}

impl Sort {
    fn index(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Downloads => "downloads",
            Self::Newest => "newest",
            Self::Updated => "updated",
        }
    }
}

fn validate_game_version(version: Option<&str>) -> super::Result<Option<&str>> {
    let Some(version) = version.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if version.len() > 40
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
    {
        return Err("Введіть версію Minecraft, наприклад 1.21.1.".into());
    }
    Ok(Some(version))
}

async fn target(
    kind: &Kind,
    profile: Option<String>,
) -> super::Result<Option<data::InstanceMetadata>> {
    if let Some(id) = profile.filter(|_| kind.content_type().is_some()) {
        Ok(Some(
            instance::get(&id).await?.ok_or("Профіль не знайдено.")?,
        ))
    } else {
        Ok(None)
    }
}

fn compatible(
    version: &data::Version,
    target: Option<&data::InstanceMetadata>,
    kind: Kind,
) -> bool {
    target.is_none_or(|profile| {
        let content = &profile.applied_content_set;
        version.game_versions.contains(&content.game_version)
            && kind.loader(profile).is_none_or(|required| {
                version.loaders.iter().any(|loader| loader == required)
            })
    })
}

pub(super) async fn installed_mod_versions(
    id: &str,
    path: &str,
) -> super::Result<Value> {
    let (profile, item) = Box::pin(installed_mod(id, path)).await?;
    let project = item.project.ok_or("Мод не пов’язаний із Modrinth.")?;
    let current_id = item.version.map(|version| version.id);
    let mut versions = Box::pin(cache::get_project_versions(
        &project.id,
        Some(data::CacheBehaviour::MustRevalidate),
    ))
    .await?
    .unwrap_or_default();
    versions.sort_by_key(|version| std::cmp::Reverse(version.date_published));
    let options = versions
        .into_iter()
        .filter(|version| compatible(version, Some(&profile), Kind::Mod))
        .map(|version| {
            json!({
                "id": version.id,
                "name": version.version_number,
                "channel": version.version_type,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({ "current_id": current_id, "options": options }))
}

pub(super) async fn switch_installed_mod(
    id: &str,
    path: &str,
    version: &str,
) -> super::Result<()> {
    super::require_stopped(id).await?;
    let (profile, item) = Box::pin(installed_mod(id, path)).await?;
    let project = item.project.ok_or("Мод не пов’язаний із Modrinth.")?;
    let selected = cache::get_version(version, None)
        .await?
        .ok_or("Версію не знайдено.")?;
    if selected.project_id != project.id
        || !compatible(&selected, Some(&profile), Kind::Mod)
    {
        return Err("Версія несумісна або належить іншому моду.".into());
    }
    if item.version.is_some_and(|current| current.id == version) {
        return Ok(());
    }
    Box::pin(instance::switch_project_version_with_dependencies(
        id, path, version,
    ))
    .await?;
    Ok(())
}

async fn installed_mod(
    id: &str,
    path: &str,
) -> super::Result<(data::InstanceMetadata, data::ContentItem)> {
    let profile = instance::get(id).await?.ok_or("Профіль не знайдено.")?;
    let item = Box::pin(instance::get_content_items(id, None))
        .await?
        .into_iter()
        .find(|item| {
            item.file_path == path
                && item.project_type == data::ProjectType::Mod
        })
        .ok_or("Мод не знайдено в профілі.")?;
    if profile.quarantined || item.locked || item.synced_pack.is_some() {
        return Err("Версію цього мода не можна змінити.".into());
    }
    Ok((profile, item))
}

pub(super) async fn handle(request: Request) -> super::Result<Value> {
    Ok(match request {
        Request::Search {
            source,
            query,
            kind,
            profile,
            offset,
            sort,
            game_version,
            loader,
        } => {
            let offset = offset
                .map(|offset| offset.parse::<u32>())
                .transpose()?
                .unwrap_or(0);
            if source.as_deref() == Some("curseforge") {
                return Box::pin(search_curseforge(
                    &query,
                    kind,
                    offset,
                    sort,
                    game_version,
                    loader,
                ))
                .await;
            }
            let target = target(&kind, profile).await?;
            if kind == Kind::Server {
                return Box::pin(search_servers(&query, offset, sort)).await;
            }
            let mut filters =
                vec![vec![format!("project_type:{}", kind.key())]];
            if let Some(profile) = target {
                if kind == Kind::Mod
                    && profile.applied_content_set.loader == data::ModLoader::Vanilla
                {
                    // Vanilla / Horizon profiles don't have a Modrinth mod loader category;
                    // avoid filtering by `categories:vanilla` (which always yields 0 hits).
                } else {
                    filters.push(vec![format!(
                        "versions:{}",
                        profile.applied_content_set.game_version
                    )]);
                    if kind == Kind::Mod {
                        filters.push(vec![format!(
                            "categories:{}",
                            profile.applied_content_set.loader.as_str()
                        )]);
                        filters.push(vec![
                            "environment:client_and_server".to_owned(),
                            "environment:client_only".to_owned(),
                            "environment:client_only_server_optional".to_owned(),
                            "environment:singleplayer_only".to_owned(),
                            "environment:server_only_client_optional".to_owned(),
                            "environment:client_or_server".to_owned(),
                            "environment:client_or_server_prefers_both".to_owned(),
                        ]);
                    }
                }
            } else {
                if let Some(version) = validate_game_version(game_version.as_deref())? {
                    filters.push(vec![format!("versions:{version}")]);
                }
                if let Some(loader) = loader {
                    filters
                        .push(vec![format!("categories:{}", loader.as_str())]);
                }
            }
            let facets = serde_json::to_string(&filters)?;
            let offset_param = offset.to_string();
            let query = query.trim();
            let query = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs([
                    ("query", query),
                    (
                        "index",
                        sort.unwrap_or(if query.is_empty() {
                            Sort::Downloads
                        } else {
                            Sort::Relevance
                        })
                        .index(),
                    ),
                    ("facets", facets.as_str()),
                    ("offset", offset_param.as_str()),
                    ("limit", "20"),
                ])
                .finish();
            let Some(results) =
                cache::get_search_results(&format!("?{query}"), None).await?
            else {
                return Err("Modrinth не повернув результати пошуку.".into());
            };
            let mut installed = std::collections::HashSet::new();
            if kind == Kind::Modpack
                && theseus::settings::get().await?.hide_installed_modpacks
            {
                for profile in instance::list().await? {
                    if let data::InstanceLink::ModrinthModpack {
                        project_id,
                        ..
                    } = profile.link
                    {
                        installed.insert(project_id);
                    }
                }
            }
            let next_offset =
                offset.saturating_add(results.result.hits.len() as u32);
            let hits: Vec<_> = results.result.hits.into_iter()
                .filter(|hit| !installed.contains(&hit.project_id))
                .map(|hit| json!({
                "id": hit.project_id, "name": hit.title, "description": hit.description, "author": hit.author,
                "icon": hit.icon_url,
                "downloads": hit.downloads,
                "categories": hit.categories.into_iter().take(4).collect::<Vec<_>>(),
            })).collect();
            json!({
                "hits": hits,
                "next_offset": (next_offset > offset && next_offset < results.result.total_hits).then_some(next_offset),
            })
        }
        Request::Versions {
            project,
            kind,
            profile,
        } => {
            let target = target(&kind, profile).await?;
            let mut versions = cache::get_project_versions(&project, None)
                .await?
                .unwrap_or_default();
            versions.sort_by_key(|version| {
                std::cmp::Reverse(version.date_published)
            });
            json!(versions.into_iter().filter(|version| compatible(version, target.as_ref(), kind))
                .map(|version| json!({ "id": version.id, "name": version.version_number, "channel": version.version_type, "game_versions": version.game_versions }))
                .collect::<Vec<_>>())
        }
        Request::Project { project, kind } => {
            let project = Box::pin(cache::get_project(&project, None))
                .await?
                .ok_or("Проєкт Modrinth не знайдено.")?;
            if !kind.matches_project(&project.project_type, &project.loaders) {
                return Err(
                    "Проєкт не належить до вибраного типу контенту.".into()
                );
            }
            let mut url = url::Url::parse("https://modrinth.com/")?;
            url.path_segments_mut()
                .map_err(|_| "Не вдалося побудувати адресу проєкту.")?
                .extend([
                    kind.key(),
                    project.slug.as_deref().unwrap_or(&project.id),
                ]);
            let gallery = project
                .gallery
                .iter()
                .find(|image| image.featured)
                .or_else(|| project.gallery.first());
            let body: String = project.body.chars().take(32_768).collect();
            fn original<'a>(thumbnail: &'a str, raw: &'a str) -> &'a str {
                if url::Url::parse(raw).is_ok_and(|url| url.scheme() == "https")
                {
                    raw
                } else {
                    thumbnail
                }
            }
            json!({
                "description": project.description,
                "body": body,
                "license": project.license.name,
                "license_id": project.license.id,
                "downloads": project.downloads,
                "updated": project.updated.format("%Y-%m-%d").to_string(),
                "url": url.as_str(),
                "gallery": gallery.map(|image| original(&image.url, &image.raw_url)),
                "gallery_originals": project.gallery.iter().take(12).map(|image| original(&image.url, &image.raw_url)).collect::<Vec<_>>(),
                "gallery_images": project.gallery.iter().take(12).map(|image| &image.url).collect::<Vec<_>>(),
                "icon": project.icon_url,
            })
        }
        Request::ResolveLink { url } => {
            Box::pin(resolve_project_link(&url)).await?
        }
        Request::Install {
            project,
            version,
            kind,
            profile,
        } => {
            let target = target(&kind, profile).await?;
            let project_data = cache::get_project(&project, None)
                .await?
                .ok_or("Проєкт не знайдено.")?;
            let selected = cache::get_version(&version, None)
                .await?
                .ok_or("Версію не знайдено.")?;
            if !kind.matches_project(
                &project_data.project_type,
                &project_data.loaders,
            ) || selected.project_id != project
                || !compatible(&selected, target.as_ref(), kind)
            {
                return Err(
                    "Версія несумісна або належить іншому проєкту.".into()
                );
            }
            if let Some(content_type) = kind.content_type() {
                let profile = target
                    .ok_or("Виберіть профіль для встановлення контенту.")?;
                super::require_stopped(&profile.instance.id).await?;
                Box::pin(instance::install_project_and_wait(
                    &profile.instance.id,
                    instance::InstallProjectWithDependenciesRequest {
                        project_id: project,
                        version_id: Some(version),
                        content_type,
                        selected: Default::default(),
                    },
                ))
                .await?;
            } else if kind == Kind::Modpack {
                install::create_modpack_instance(
                    CreatePackLocation::FromVersionId {
                        project_id: project,
                        version_id: version,
                        title: project_data.title,
                        icon_url: project_data.icon_url,
                    },
                    None,
                )
                .await?;
            } else {
                return Err(
                    "Сервери додаються до списку серверів профілю.".into()
                );
            }
            Value::Null
        }
    })
}

async fn search_servers(
    query: &str,
    offset: u32,
    sort: Option<Sort>,
) -> super::Result<Value> {
    let index = match sort {
        Some(Sort::Downloads) => "minecraft_java_server.verified_plays_2w",
        Some(Sort::Newest) => "date_created",
        Some(Sort::Updated) => "date_modified",
        _ => "relevance",
    };
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("query", query.trim()),
            ("index", index),
            ("new_filters", "project_types = minecraft_java_server"),
            ("offset", &offset.to_string()),
            ("limit", "20"),
        ])
        .finish();
    let results = cache::get_search_results_v3(&format!("?{query}"), None)
        .await?
        .ok_or("Modrinth не повернув результати пошуку.")?;
    let total = results.result.total_hits;
    let next = offset.saturating_add(results.result.hits.len() as u32);
    let hits: Vec<_> = results.result.hits.into_iter().filter_map(|hit| {
        let id = hit["project_id"].as_str()?;
        let mut url = url::Url::parse("https://modrinth.com/server/").ok()?;
        url.path_segments_mut().ok()?.pop_if_empty().push(hit["slug"].as_str().unwrap_or(id));
        Some(json!({
            "id": id,
            "name": hit["name"].as_str().unwrap_or(id),
            "description": hit["summary"].as_str().or_else(|| hit["description"].as_str()).unwrap_or(""),
            "author": hit["author"].as_str().unwrap_or(""),
            "icon": hit["icon_url"].as_str().filter(|icon| !icon.is_empty()),
            "address": hit["minecraft_java_server"]["address"].as_str(),
            "url": url.as_str(),
        }))
    }).collect();
    Ok(
        json!({ "hits": hits, "next_offset": (next > offset && next < total).then_some(next) }),
    )
}

async fn resolve_project_link(value: &str) -> super::Result<Value> {
    let url = url::Url::parse(value.trim())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err("Непідтримуване посилання.".into());
    }
    let host = url.host_str().ok_or("Посилання не має адреси.")?;
    let mut parts: Vec<_> = url
        .path_segments()
        .ok_or("Непідтримуване посилання.")?
        .filter(|part| !part.is_empty())
        .collect();
    match (url.scheme(), host) {
        ("gradient-native" | "gradient" | "modrinth", _) => {
            parts.insert(0, host)
        }
        ("https", "modrinth.com" | "www.modrinth.com") => {}
        _ => {
            return Err(
                "Вставте посилання на проєкт або версію Modrinth.".into()
            );
        }
    }
    let valid_id = |id: &str| {
        !id.is_empty()
            && id.len() <= 128
            && id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || b"-_".contains(&byte)
            })
    };
    let valid_kind =
        |key| Kind::DOWNLOADABLE.iter().any(|kind| kind.key() == key);
    let (project_key, requested_kind, preferred_version) =
        match parts.as_slice() {
            [kind, id] if valid_kind(*kind) && valid_id(id) => {
                (id.to_string(), Some(*kind), None)
            }
            [kind, id, "version", version]
                if valid_kind(*kind) && valid_id(id) && valid_id(version) =>
            {
                (id.to_string(), Some(*kind), Some(version.to_string()))
            }
            ["version", id] if valid_id(id) => {
                let version = Box::pin(cache::get_version(id, None))
                    .await?
                    .ok_or("Версію не знайдено.")?;
                (version.project_id, None, Some(version.id))
            }
            _ => {
                return Err(
                    "Вставте посилання на проєкт або версію Modrinth.".into()
                );
            }
        };
    let project = Box::pin(cache::get_project(&project_key, None))
        .await?
        .ok_or("Проєкт Modrinth не знайдено.")?;
    let key = requested_kind.unwrap_or(&project.project_type);
    let kind = Kind::DOWNLOADABLE
        .into_iter()
        .find(|kind| {
            kind.key() == key
                && kind.matches_project(&project.project_type, &project.loaders)
        })
        .ok_or("Посилання має вказувати на завантажуваний проєкт Modrinth.")?;
    Ok(json!({
        "id": project.id, "name": project.title, "description": project.description,
        "kind": kind.key(), "preferred_version": preferred_version,
    }))
}

#[cfg(test)]
mod tests {
    use super::Kind;

    #[test]
    fn datapacks_can_belong_to_multitype_projects() {
        let loaders = ["fabric".into(), "datapack".into()];
        assert!(Kind::DataPack.matches_project("mod", &loaders));
        assert!(!Kind::DataPack.matches_project("mod", &["fabric".into()]));
        assert!(!Kind::ResourcePack.matches_project("mod", &loaders));
    }
}

async fn search_curseforge(
    query: &str,
    kind: Kind,
    offset: u32,
    sort: Option<Sort>,
    version: Option<String>,
    loader: Option<data::ModLoader>,
) -> super::Result<Value> {
    #[derive(Deserialize)]
    struct Page {
        data: Vec<Project>,
        pagination: Pagination,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Pagination {
        result_count: u32,
        total_count: u32,
    }

    #[derive(Deserialize)]
    struct Project {
        id: u32,
        name: String,
        summary: String,
        authors: Vec<Author>,
        logo: Option<Logo>,
        links: Links,
        #[serde(rename = "downloadCount", default)]
        download_count: u64,
        #[serde(default)]
        categories: Vec<Category>,
    }

    #[derive(Deserialize)]
    struct Category {
        name: String,
    }

    #[derive(Deserialize)]
    struct Author {
        name: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Logo {
        thumbnail_url: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Links {
        website_url: String,
    }

    const PAGE_SIZE: u32 = 20;
    const LIMIT: u32 = 10_000;
    let class_id = match kind {
        Kind::Mod => 6,
        Kind::Modpack => 4471,
        _ => {
            return Err(
                "CurseForge supports mods and modpacks in this catalog.".into(),
            );
        }
    };
    if offset > LIMIT - PAGE_SIZE {
        return Err("CurseForge search pagination limit reached.".into());
    }
    let key = std::env::var("CURSEFORGE_API_KEY")
        .ok()
        .filter(|key| !key.trim().is_empty())
        .ok_or(
            "Set CURSEFORGE_API_KEY and restart Gradient to use CurseForge.",
        )?;
    let sort_field = match sort {
        Some(Sort::Downloads) => 6,
        Some(Sort::Newest) => 11,
        Some(Sort::Updated) => 3,
        _ if query.trim().is_empty() => 2,
        _ => 1,
    };
    static CLIENT: std::sync::LazyLock<
        std::result::Result<reqwest::Client, String>,
    > = std::sync::LazyLock::new(|| {
        reqwest::Client::builder()
            .https_only(true)
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|err| format!("Failed to build HTTP client: {err}"))
    });
    let client = CLIENT.as_ref().map_err(|err| err.clone())?;
    let mut request = client
        .get("https://api.curseforge.com/v1/mods/search")
        .header("x-api-key", key.trim())
        .query(&[
            ("gameId", 432),
            ("classId", class_id),
            ("index", offset),
            ("pageSize", PAGE_SIZE),
            ("sortField", sort_field),
        ])
        .query(&[("searchFilter", query.trim()), ("sortOrder", "desc")]);
    if let Some(version) = validate_game_version(version.as_deref())? {
        request = request.query(&[("gameVersion", version)]);
    }
    if let Some(loader) = loader {
        let loader = match loader.as_str() {
            "forge" => 1,
            "fabric" => 4,
            "quilt" => 5,
            "neoforge" => 6,
            _ => return Err("Unsupported CurseForge mod loader.".into()),
        };
        request = request.query(&[("modLoaderType", loader)]);
    }
    let response = request.send().await?;
    if matches!(response.status().as_u16(), 401 | 403) {
        return Err("CurseForge rejected the API key or denied access.".into());
    }
    let page: Page = response.error_for_status()?.json().await?;
    let next = offset.saturating_add(page.pagination.result_count);
    Ok(json!({
        "hits": page.data.into_iter().map(|project| json!({
            "id": project.id.to_string(),
            "name": project.name,
            "description": project.summary,
            "author": project.authors.into_iter().map(|author| author.name).collect::<Vec<_>>().join(", "),
            "icon": project.logo.map(|logo| logo.thumbnail_url).filter(|u| u.starts_with("https://")),
            "url": Some(project.links.website_url).filter(|u| u.starts_with("https://")),
            "downloads": project.download_count,
            "categories": project.categories.into_iter().map(|c| c.name).take(4).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "next_offset": (next > offset && next < page.pagination.total_count && next <= LIMIT - PAGE_SIZE).then_some(next),
    }))
}
