import 'dart:convert';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:file_picker/file_picker.dart';
import 'package:path_provider/path_provider.dart';
import 'package:http/http.dart' as http;
import 'package:agni_college_bus_tracker/models/document.dart';
import 'package:agni_college_bus_tracker/models/uploaded_file.dart';
import 'package:agni_college_bus_tracker/models/user.dart';
import 'package:agni_college_bus_tracker/services/api_service.dart';
import 'package:agni_college_bus_tracker/services/auth_service.dart';
import 'package:go_router/go_router.dart';

// File service for handling file operations
class FileService extends ChangeNotifier {
  static const _filesKey = 'files';

  final AuthService _authService;
  List<UploadedFile> _files = [];
  bool _isLoadingFromBackend = false;

  FileService(this._authService);

  List<UploadedFile> get files => _files;
  bool get isLoadingFromBackend => _isLoadingFromBackend;
  String get _storageKey =>
      '${_filesKey}_${_authService.currentUser?.id ?? 'anonymous'}';

  Future<void> initialize() async {
    _files = [];
    final synced = await _syncDocumentsFromBackend();

    if (!synced) {
      final prefs = await SharedPreferences.getInstance();
      final filesJson = prefs.getStringList(_storageKey) ?? [];
      if (filesJson.isNotEmpty) {
        _files =
            filesJson.map((f) => UploadedFile.fromJson(jsonDecode(f))).toList();
      }
    }
    notifyListeners();
  }

  Future<bool> _syncDocumentsFromBackend() async {
    try {
      _isLoadingFromBackend = true;
      notifyListeners();

      final response = await http.get(
        Uri.parse('${ApiService.baseUrl}/documents'),
        headers: await ApiService.getHeaders(),
      );

      if (response.statusCode == 200) {
        final List<dynamic> data = json.decode(response.body);
        _files = data.map((doc) {
          // Backend returns id as int, convert to String
          final docId = doc['id']?.toString() ?? '';
          return UploadedFile(
            id: docId,
            name: doc['name'] ?? '',
            path: doc['url'] ?? '',
            type: _parseDocumentType(doc['file_type'] ?? 'other'),
          );
        }).toList();

        await _saveFiles();
        return true;
      }
      debugPrint(
          'Failed to sync documents: ${response.statusCode} - ${response.body}');
    } catch (e) {
      debugPrint('Error syncing documents from backend: $e');
    } finally {
      _isLoadingFromBackend = false;
      notifyListeners();
    }
    return false;
  }

  DocumentType _parseDocumentType(String fileType) {
    switch (fileType.toLowerCase()) {
      case 'pdf':
        return DocumentType.pdf;
      case 'image':
        return DocumentType.image;
      default:
        return DocumentType.other;
    }
  }

  Future<void> _saveFiles() async {
    final prefs = await SharedPreferences.getInstance();
    final filesJson = _files.map((f) => jsonEncode(f.toJson())).toList();
    await prefs.setStringList(_storageKey, filesJson);
  }

  Future<void> _uploadFileToBackend(String filePath, String name) async {
    try {
      final token = await ApiService.getToken();
      final url = Uri.parse('${ApiService.baseUrl}/documents/upload');
      final request = http.MultipartRequest('POST', url);
      request.headers.addAll({
        if (token != null) 'Authorization': 'Bearer $token',
      });
      request.fields['name'] = name;
      request.files.add(await http.MultipartFile.fromPath(
        'file',
        filePath,
      ));
      final streamedResponse = await request.send();
      final response = await http.Response.fromStream(streamedResponse);
      if (response.statusCode == 200 || response.statusCode == 201) {
        debugPrint('File uploaded successfully to backend');
      } else {
        debugPrint(
            'Failed to upload file to backend: ${response.statusCode} - ${response.body}');
      }
    } catch (e) {
      debugPrint('Error uploading file to backend: $e');
    }
  }

  Future<void> addFile({List<User>? allUsers}) async {
    try {
      FilePickerResult? result = await FilePicker.platform.pickFiles(
        type: FileType.custom,
        allowedExtensions: ['jpg', 'jpeg', 'png', 'pdf'],
      );

      if (result != null) {
        final pickedFile = result.files.single;
        if (pickedFile.path != null) {
          await _uploadFileToBackend(pickedFile.path!, pickedFile.name);
          await refreshDocuments();
        }
      }
    } catch (e) {
      debugPrint('Error adding file: $e');
    }
  }

  Future<PlatformFile?> pickFile() async {
    FilePickerResult? result = await FilePicker.platform.pickFiles();
    if (result != null) {
      return result.files.first;
    }
    return null;
  }

  Future<void> uploadFile(
      PlatformFile file, String title, String description) async {
    try {
      if (file.path != null) {
        await _uploadFileToBackend(file.path!, title);
        await refreshDocuments();
      }
    } catch (e) {
      debugPrint('Error uploading file: $e');
    }
  }

  /// Build the full URL for a document path
  String _buildFullUrl(String path) {
    if (path.startsWith('http')) {
      return path;
    }
    // Path is relative like /uploads/filename
    // The baseUrl is like https://domain/api
    // We need to strip /api to get the root domain
    final baseUrl = ApiService.baseUrl;
    final rootUrl = baseUrl.replaceFirst(RegExp(r'/api$'), '');
    return '$rootUrl$path';
  }

  Future<void> openFile(BuildContext context, UploadedFile file) async {
    // If file is from backend, open/download via backend URL
    if (file.path.startsWith('/') || file.path.contains('http')) {
      showDialog(
        context: context,
        barrierDismissible: false,
        builder: (context) => const Center(
          child: CircularProgressIndicator(),
        ),
      );

      try {
        // Build the full URL correctly
        String fullUrl = _buildFullUrl(file.path);

        final token = await ApiService.getToken();
        final headers = {
          if (token != null) 'Authorization': 'Bearer $token',
        };

        var response = await http.get(Uri.parse(fullUrl), headers: headers);

        // Fallback: If static /uploads/ returns 404, try the /api/documents/{id}/file endpoint
        if (response.statusCode != 200 && file.id.isNotEmpty) {
          final downloadUrl = '${ApiService.baseUrl}/documents/${file.id}/file';
          final fallbackResponse =
              await http.get(Uri.parse(downloadUrl), headers: headers);
          if (fallbackResponse.statusCode == 200) {
            response = fallbackResponse;
          }
        }

        if (context.mounted) {
          Navigator.of(context).pop(); // Dismiss loading indicator
        }

        if (response.statusCode == 200) {
          final tempDir = await getTemporaryDirectory();
          final tempFile = File('${tempDir.path}/${file.name}');
          await tempFile.writeAsBytes(response.bodyBytes);

          if (context.mounted) {
            context.push('/file-viewer',
                extra: UploadedFile(
                  id: file.id,
                  name: file.name,
                  path: tempFile.path,
                  type: file.type,
                ));
          }
        } else {
          if (context.mounted) {
            ScaffoldMessenger.of(context).showSnackBar(
              SnackBar(
                  content:
                      Text('Failed to download file: ${response.statusCode}')),
            );
          }
        }
      } catch (e) {
        if (context.mounted) {
          Navigator.of(context).pop(); // Dismiss loading indicator
          ScaffoldMessenger.of(context).showSnackBar(
            SnackBar(content: Text('Error downloading file: $e')),
          );
        }
      }
    } else {
      // Local file
      context.push('/file-viewer', extra: file);
    }
  }

  Future<File> downloadFile(UploadedFile file) async {
    final documentId = int.tryParse(file.id);
    if (documentId == null) {
      throw StateError('This document cannot be downloaded while offline.');
    }

    final headers = await ApiService.getHeaders();
    var response = await http.get(
      Uri.parse('${ApiService.baseUrl}/documents/$documentId/download'),
      headers: headers,
    );
    if (response.statusCode != 200) {
      response = await http.get(
        Uri.parse('${ApiService.baseUrl}/documents/$documentId/file'),
        headers: headers,
      );
    }
    if (response.statusCode != 200) {
      throw StateError('Download failed (${response.statusCode}).');
    }

    final safeName = file.name
        .replaceAll(RegExp(r'[<>:"/\\|?*\x00-\x1F]'), '_')
        .trim()
        .replaceAll(RegExp(r'^[. ]+|[. ]+$'), '');
    final filename = safeName.isEmpty ? 'document-$documentId' : safeName;
    final downloadsDirectory = Directory(
        '${(await getApplicationDocumentsDirectory()).path}${Platform.pathSeparator}downloads');
    await downloadsDirectory.create(recursive: true);
    final downloadedFile = File(
        '${downloadsDirectory.path}${Platform.pathSeparator}${documentId}_$filename');
    await downloadedFile.writeAsBytes(response.bodyBytes, flush: true);
    return downloadedFile;
  }

  // Periodic sync - call this periodically from main app
  Future<void> refreshDocuments() async {
    await _syncDocumentsFromBackend();
  }

  Future<void> deleteFile(String id, {required bool globally}) async {
    final documentId = int.tryParse(id);
    if (documentId == null) {
      throw StateError('This document cannot be deleted while offline.');
    }
    final deleted = globally
        ? await ApiService.deleteDocument(documentId)
        : await ApiService.dismissDocument(documentId);
    if (!deleted) {
      throw StateError('Could not delete the document. Please try again.');
    }

    _files.removeWhere((f) => f.id == id);
    await _saveFiles();
    notifyListeners();
  }

  void clearForLogout() {
    _files = [];
    notifyListeners();
  }
}
