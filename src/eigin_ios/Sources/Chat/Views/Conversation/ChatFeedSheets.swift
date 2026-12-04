import PhotosUI
import SwiftUI
import UIKit

/// Presentation state for the sheets a ``ChatFeed`` can host. Grouped so the feed
/// carries one observable object instead of a flag per modal.
@Observable @MainActor
final class ChatFeedSheetState {
    var selectedError: ConnectionError?
    let browsing = RequestSheetPresentation<BrowsingRequest>()
    var browsingPageReady = false
    var showActionSheet = false
    var showSpacePicker = false
    var showPhotoPicker = false
    var showCamera = false
    var selectedPhotoItems: [PhotosPickerItem] = []
}

/// Hosts every sheet, picker, and cover a ``ChatFeed`` presents, keyed off
/// ``ChatFeedSheetState``. Keeps sheet routing out of the feed's body so a change
/// to one modal can't disturb scroll or input layout.
struct ChatFeedSheets: ViewModifier {
    @Bindable var state: ChatFeedSheetState
    let context: FeedContext
    let interactions: FeedInteractions

    func body(content: Content) -> some View {
        content
            // Mirror incoming interaction requests into local presentation state.
            .onChange(of: interactions.browsingRequest, initial: true) { _, new in
                state.browsing.update(new)
            }
            .appSheet(
                isPresented: Binding(
                    get: { state.selectedError != nil },
                    set: { if !$0 { state.selectedError = nil } }
                ),
                title: state.selectedError?.title ?? "Error",
                description: state.selectedError?.suggestion,
                detents: [.medium, .large]
            ) {
                if let error = state.selectedError {
                    ErrorDetailSheet(error: error)
                }
            }
            .modifier(PermissionSheet(
                request: interactions.permissionRequest,
                agentName: context.agentName,
                onResponse: { response, requestID in
                    interactions.onPermissionResponse?(response, requestID)
                }
            ))
            // Only its own buttons answer it: a swipe can't tell Not now from
            // closing a sheet that just connected.
            .sheet(item: Binding(
                get: { interactions.connectionRequest },
                set: { _ in }
            )) { request in
                ConnectCapabilitySheet(request: request) { result in
                    interactions.onConnectionResolved?(result, request.id)
                }
                .interactiveDismissDisabled()
            }
            .appSheet(
                isPresented: Binding(
                    get: { state.browsing.isPresented },
                    set: { state.browsing.isPresented = $0 }
                ),
                title: Localized.Browsing.title,
                description: state.browsingPageReady
                    ? Localized.Agent.Status.readingPage(actorName)
                    : Localized.Agent.Status.loadingPage(actorName),
                detents: [.medium],
                showsDismissButton: false,
                onDismiss: {
                    state.browsingPageReady = false
                    if let request = state.browsing.didDismiss() {
                        interactions.onBrowsingComplete?(
                            .error("User dismissed the browser before request completed."),
                            request.id
                        )
                    }
                }
            ) {
                if let request = state.browsing.active {
                    WebBrowsingSheetContent(
                        request: request,
                        onComplete: { result in
                            guard state.browsing.active?.id == request.id else { return }
                            state.browsing.isPresented = false
                            interactions.onBrowsingComplete?(result, request.id)
                        },
                        onPageReadyChanged: { ready in
                            if state.browsing.active?.id == request
                                .id { state.browsingPageReady = ready }
                        }
                    )
                }
            }
            .appSheet(
                isPresented: $state.showActionSheet,
                title: Localized.Actions.title,
                detents: [.medium],
                fitsContent: true
            ) {
                ActionSheetContent(actions: actionSheetItems)
            }
            .photosPicker(
                isPresented: $state.showPhotoPicker,
                selection: $state.selectedPhotoItems,
                maxSelectionCount: max(
                    ChatViewModel.maxStagedAttachments - context.stagedAttachments.count, 1
                ),
                matching: .images
            )
            .onChange(of: state.selectedPhotoItems) { _, items in
                guard !items.isEmpty else { return }
                // Clear before loading so a mid-load re-open can't re-stage the same images.
                state.selectedPhotoItems = []
                Task {
                    for item in items {
                        if let data = try? await item.loadTransferable(type: Data.self),
                           let image = UIImage(data: data)
                        {
                            context.onStageImage?(image)
                        }
                    }
                }
            }
            .fullScreenCover(isPresented: $state.showCamera) {
                CameraPickerView(
                    onCapture: { image in
                        state.showCamera = false
                        context.onStageImage?(image)
                    },
                    onCancel: { state.showCamera = false }
                )
                .ignoresSafeArea()
            }
            .appSheet(
                isPresented: $state.showSpacePicker,
                title: Localized.Debug.moveToSpaceTitle,
                detents: [.medium, .large],
                fitsContent: true
            ) {
                SpacePickerSheetContent(
                    spaces: context.spaces,
                    currentSpaceID: context.currentSpaceID,
                    onSelect: { spaceID in context.onMoveToSpace?(spaceID) }
                )
            } secondary: {
                if context.currentSpaceID != nil {
                    AppButton(
                        Localized.Space.removeFromSpace,
                        variant: .destructive
                    ) {
                        context.onMoveToSpace?(nil)
                    }
                    .padding(.horizontal, Sizing.PageLayout.ContentGrouping.Px.mobile)
                }
            }
    }

    private var actorName: String {
        context.agentName.isEmpty || context.agentName.count > 20 ? "Agent" : context.agentName
    }

    /// Action-sheet items for the input's action button, based on available capabilities.
    private var actionSheetItems: [ActionItem] {
        var items: [ActionItem] = []

        if context.supportsVision,
           context.stagedAttachments.count < ChatViewModel.maxStagedAttachments
        {
            items.append(ActionItem(
                label: Localized.Attachment.takePhoto,
                icon: Image(systemName: "camera"),
                action: {
                    state.showActionSheet = false
                    if UIImagePickerController.isSourceTypeAvailable(.camera) {
                        state.showCamera = true
                    }
                }
            ))
            items.append(ActionItem(
                label: Localized.Attachment.attachImage,
                icon: Image(systemName: "photo"),
                action: {
                    state.showActionSheet = false
                    state.showPhotoPicker = true
                }
            ))
        }

        if context.onMoveToSpace != nil, !context.spaces.isEmpty {
            items.append(ActionItem(
                label: Localized.Debug.moveToSpaceTitle,
                icon: Iconography.Brand.security,
                action: {
                    state.showActionSheet = false
                    state.showSpacePicker = true
                }
            ))
        }

        return items
    }
}
