import AppKit
import ImageIO
import SceneKit
import SwiftUI

struct SkinModel3DView: NSViewRepresentable {
    let skinTextureData: Data?
    let capeTextureData: Data?
    let isSlim: Bool

    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    func makeNSView(context: Context) -> RotatableSkinSCNView {
        let view = RotatableSkinSCNView()
        let scene = SCNScene()
        scene.background.contents = NSColor.clear

        let cameraNode = SCNNode()
        cameraNode.camera = SCNCamera()
        cameraNode.camera?.fieldOfView = 34
        cameraNode.position = SCNVector3(0, 1.5, 52)
        scene.rootNode.addChildNode(cameraNode)

        let ambient = SCNNode()
        ambient.light = SCNLight()
        ambient.light?.type = .ambient
        ambient.light?.intensity = 650
        scene.rootNode.addChildNode(ambient)

        let keyLight = SCNNode()
        keyLight.light = SCNLight()
        keyLight.light?.type = .directional
        keyLight.light?.intensity = 550
        keyLight.eulerAngles = SCNVector3(-0.4, 0.5, 0)
        scene.rootNode.addChildNode(keyLight)

        let characterNode = SCNNode()
        characterNode.eulerAngles = SCNVector3(0.08, 0.35, 0)
        scene.rootNode.addChildNode(characterNode)

        view.scene = scene
        view.characterNode = characterNode
        view.allowsCameraControl = false
        view.autoenablesDefaultLighting = false
        view.backgroundColor = .clear
        view.antialiasingMode = .multisampling4X

        context.coordinator.characterNode = characterNode
        context.coordinator.lastSkinData = skinTextureData
        context.coordinator.lastCapeData = capeTextureData
        context.coordinator.lastSlim = isSlim
        rebuildModel(in: context.coordinator, on: view)
        return view
    }

    func updateNSView(_ nsView: RotatableSkinSCNView, context: Context) {
        let coord = context.coordinator
        if coord.lastSkinData != skinTextureData
            || coord.lastCapeData != capeTextureData
            || coord.lastSlim != isSlim {
            coord.lastSkinData = skinTextureData
            coord.lastCapeData = capeTextureData
            coord.lastSlim = isSlim
            rebuildModel(in: coord, on: nsView)
        }
    }

    private static func decodeCGImage(_ data: Data) -> CGImage? {
        if let source = CGImageSourceCreateWithData(data as CFData, nil),
           let image = CGImageSourceCreateImageAtIndex(source, 0, nil) {
            return image
        }
        return NSImage(data: data)?.cgImage(forProposedRect: nil, context: nil, hints: nil)
    }

    private func rebuildModel(in coordinator: Coordinator, on view: SCNView) {
        guard let root = coordinator.characterNode else { return }
        SCNTransaction.begin()
        SCNTransaction.disableActions = true
        defer {
            SCNTransaction.commit()
            SCNTransaction.flush()
            view.needsDisplay = true
            view.setNeedsDisplay(view.bounds)
        }
        root.childNodes.forEach { $0.removeFromParentNode() }

        guard let skinTextureData,
              let cgSkin = Self.decodeCGImage(skinTextureData) else {
            return
        }

        let modern = cgSkin.height == 64
        let armW: CGFloat = (isSlim && modern) ? 3 : 4
        let armX: CGFloat = 4 + armW / 2

        // Head (8x8x8)
        root.addChildNode(makePart(
            atlas: cgSkin,
            size: (8, 8, 8),
            pos: (0, 12, 0),
            uv: (8, 0, 8, 8, 8),
            isOverlay: false
        ))
        if modern {
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (8.7, 8.7, 8.7),
                pos: (0, 12, 0),
                uv: (40, 0, 8, 8, 8),
                isOverlay: true
            ))
        }

        // Torso (8x12x4)
        root.addChildNode(makePart(
            atlas: cgSkin,
            size: (8, 12, 4),
            pos: (0, 2, 0),
            uv: (20, 16, 8, 12, 4),
            isOverlay: false
        ))
        if modern {
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (8.5, 12.5, 4.5),
                pos: (0, 2, 0),
                uv: (20, 32, 8, 12, 4),
                isOverlay: true
            ))
        }

        // Right Arm (-X in SceneKit)
        root.addChildNode(makePart(
            atlas: cgSkin,
            size: (armW, 12, 4),
            pos: (-armX, 2, 0),
            uv: (44, 16, Int(armW), 12, 4),
            isOverlay: false
        ))
        if modern {
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (armW + 0.5, 12.5, 4.5),
                pos: (-armX, 2, 0),
                uv: (44, 32, Int(armW), 12, 4),
                isOverlay: true
            ))
        }

        // Left Arm (+X in SceneKit)
        if modern {
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (armW, 12, 4),
                pos: (armX, 2, 0),
                uv: (36, 48, Int(armW), 12, 4),
                isOverlay: false
            ))
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (armW + 0.5, 12.5, 4.5),
                pos: (armX, 2, 0),
                uv: (52, 48, Int(armW), 12, 4),
                isOverlay: true
            ))
        } else {
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (armW, 12, 4),
                pos: (armX, 2, 0),
                uv: (44, 16, Int(armW), 12, 4),
                isOverlay: false
            ))
        }

        // Right Leg (-X)
        root.addChildNode(makePart(
            atlas: cgSkin,
            size: (4, 12, 4),
            pos: (-2, -10, 0),
            uv: (4, 16, 4, 12, 4),
            isOverlay: false
        ))
        if modern {
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (4.5, 12.5, 4.5),
                pos: (-2, -10, 0),
                uv: (4, 32, 4, 12, 4),
                isOverlay: true
            ))
        }

        // Left Leg (+X)
        if modern {
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (4, 12, 4),
                pos: (2, -10, 0),
                uv: (20, 48, 4, 12, 4),
                isOverlay: false
            ))
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (4.5, 12.5, 4.5),
                pos: (2, -10, 0),
                uv: (4, 48, 4, 12, 4),
                isOverlay: true
            ))
        } else {
            root.addChildNode(makePart(
                atlas: cgSkin,
                size: (4, 12, 4),
                pos: (2, -10, 0),
                uv: (4, 16, 4, 12, 4),
                isOverlay: false
            ))
        }

        // Cape (10x16x1)
        if let capeTextureData,
           let cgCape = Self.decodeCGImage(capeTextureData) {
            let capeNode = makePart(
                atlas: cgCape,
                size: (10, 16, 1),
                pos: (0, 0, -2.6),
                uv: (1, 0, 10, 16, 1),
                isOverlay: false
            )
            capeNode.eulerAngles = SCNVector3(-0.18, 0, 0)
            root.addChildNode(capeNode)
        }
    }

    private func makePart(
        atlas: CGImage,
        size: (CGFloat, CGFloat, CGFloat),
        pos: (CGFloat, CGFloat, CGFloat),
        uv: (Int, Int, Int, Int, Int),
        isOverlay: Bool
    ) -> SCNNode {
        let (x, y, w, h, d) = uv
        // Minecraft box UV layout relative to (x, y):
        // Top: (x, y, w, d), Bottom: (x + w, y, w, d)
        // Right (-X): (x - d, y + d, d, h), Front (+Z): (x, y + d, w, h)
        // Left (+X): (x + w, y + d, d, h), Back (-Z): (x + w + d, y + d, w, h)
        let rects: [CGRect] = [
            CGRect(x: x, y: y + d, width: w, height: h),             // Front (+Z)
            CGRect(x: x + w, y: y + d, width: d, height: h),         // Right (+X)
            CGRect(x: x + w + d, y: y + d, width: w, height: h),     // Back (-Z)
            CGRect(x: x - d, y: y + d, width: d, height: h),         // Left (-X)
            CGRect(x: x, y: y, width: w, height: d),                 // Top (+Y)
            CGRect(x: x + w, y: y, width: w, height: d)              // Bottom (-Y)
        ]

        let materials: [SCNMaterial] = rects.map { rect in
            let mat = SCNMaterial()
            if let cropped = atlas.cropping(to: rect) {
                mat.diffuse.contents = NSImage(cgImage: cropped, size: rect.size)
            }
            mat.diffuse.magnificationFilter = .nearest
            mat.diffuse.minificationFilter = .nearest
            mat.diffuse.mipFilter = .none
            mat.lightingModel = .lambert
            if isOverlay {
                mat.isDoubleSided = true
                mat.transparencyMode = .aOne
            }
            return mat
        }

        let box = SCNBox(width: size.0, height: size.1, length: size.2, chamferRadius: 0)
        box.materials = materials
        let node = SCNNode(geometry: box)
        node.position = SCNVector3(pos.0, pos.1, pos.2)
        return node
    }

    final class Coordinator {
        var characterNode: SCNNode?
        var lastSkinData: Data?
        var lastCapeData: Data?
        var lastSlim = false
    }
}

final class RotatableSkinSCNView: SCNView {
    weak var characterNode: SCNNode?
    private var lastPoint: NSPoint?

    override func mouseDown(with event: NSEvent) {
        lastPoint = convert(event.locationInWindow, from: nil)
    }

    override func mouseDragged(with event: NSEvent) {
        guard let characterNode else { return }
        let point = convert(event.locationInWindow, from: nil)
        if let lastPoint {
            let dx = point.x - lastPoint.x
            let dy = point.y - lastPoint.y
            characterNode.eulerAngles.y += dx * 0.015
            let nextX = characterNode.eulerAngles.x - dy * 0.01
            characterNode.eulerAngles.x = max(-0.35, min(0.35, nextX))
        }
        lastPoint = point
    }

    override func mouseUp(with event: NSEvent) {
        lastPoint = nil
    }
}
